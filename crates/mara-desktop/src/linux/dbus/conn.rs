//! Blocking D-Bus Unix socket client with background reader thread for
//! signals and incoming method calls (used by notifications, tray, and portals).

use super::wire::{MSG_ERROR, MSG_METHOD_CALL, MSG_METHOD_RETURN, MSG_SIGNAL, Message, Value};
use crate::{DesktopError, Result};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) type SignalHandler = Box<dyn Fn(&Message) + Send + Sync>;
pub(crate) type MethodHandler = Box<dyn Fn(&Message) -> Option<Vec<Value>> + Send + Sync>;

struct Inner {
    writer: Mutex<UnixStream>,
    next_serial: AtomicU32,
    pending: Mutex<HashMap<u32, Sender<Result<Message>>>>,
    signal_handlers: Mutex<Vec<SignalHandler>>,
    method_handler: Mutex<Option<MethodHandler>>,
    closed: AtomicBool,
    unique_name: Mutex<String>,
}

/// Shared handle to an active D-Bus session connection.
#[derive(Clone)]
pub(crate) struct DbusClient {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for DbusClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DbusClient")
            .field("unique_name", &lock(&self.inner.unique_name))
            .finish()
    }
}

fn current_uid_hex() -> String {
    let uid = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("Uid:"))
                .and_then(|rest| rest.split_whitespace().next())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "1000".into());
    let mut hex = String::with_capacity(uid.len() * 2);
    for b in uid.bytes() {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

fn parse_bus_addresses(raw: &str) -> Vec<SocketAddr> {
    let mut addrs = Vec::new();
    for entry in raw.split(';') {
        let Some(params) = entry.trim().strip_prefix("unix:") else {
            continue;
        };
        for pair in params.split(',') {
            if let Some(path) = pair.strip_prefix("path=")
                && let Ok(addr) = SocketAddr::from_pathname(path)
            {
                addrs.push(addr);
            } else if let Some(abs) = pair.strip_prefix("abstract=")
                && let Ok(addr) = SocketAddr::from_abstract_name(abs.as_bytes())
            {
                addrs.push(addr);
            }
        }
    }
    addrs
}

fn default_bus_stream() -> Result<UnixStream> {
    if let Ok(env) = std::env::var("DBUS_SESSION_BUS_ADDRESS") {
        for addr in parse_bus_addresses(&env) {
            if let Ok(stream) = UnixStream::connect_addr(&addr) {
                return Ok(stream);
            }
        }
    }
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        let path = std::path::PathBuf::from(runtime).join("bus");
        if let Ok(stream) = UnixStream::connect(&path) {
            return Ok(stream);
        }
    }
    Err(DesktopError::Unsupported(
        "could not connect to D-Bus session bus",
    ))
}

fn sasl_auth(stream: &mut UnixStream) -> Result<()> {
    stream.write_all(b"\0")?;
    let cmd = format!("AUTH EXTERNAL {}\r\n", current_uid_hex());
    stream.write_all(cmd.as_bytes())?;
    stream.flush()?;

    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    if !line.starts_with("OK ") {
        return Err(DesktopError::Protocol(format!(
            "D-Bus EXTERNAL auth failed: {}",
            line.trim()
        )));
    }
    stream.write_all(b"BEGIN\r\n")?;
    stream.flush()?;
    Ok(())
}

impl DbusClient {
    /// Connects to the session bus and runs `org.freedesktop.DBus.Hello`.
    pub fn connect_session() -> Result<Self> {
        let mut stream = default_bus_stream()?;
        stream.set_read_timeout(None)?;
        sasl_auth(&mut stream)?;
        let reader_stream = stream.try_clone()?;

        let inner = Arc::new(Inner {
            writer: Mutex::new(stream),
            next_serial: AtomicU32::new(1),
            pending: Mutex::new(HashMap::new()),
            signal_handlers: Mutex::new(Vec::new()),
            method_handler: Mutex::new(None),
            closed: AtomicBool::new(false),
            unique_name: Mutex::new(String::new()),
        });

        let bg = inner.clone();
        thread::Builder::new()
            .name("mara-dbus".into())
            .spawn(move || reader_loop(reader_stream, bg))
            .map_err(|e| DesktopError::Os(format!("spawn D-Bus reader failed: {e}")))?;

        let client = Self { inner };
        let reply = client.call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Hello",
            Vec::new(),
        )?;
        if let Some(name) = reply.first().and_then(Value::as_str) {
            *lock(&client.inner.unique_name) = name.to_owned();
        }
        Ok(client)
    }

    pub fn unique_name(&self) -> String {
        lock(&self.inner.unique_name).clone()
    }

    pub fn on_signal(&self, handler: impl Fn(&Message) + Send + Sync + 'static) {
        lock(&self.inner.signal_handlers).push(Box::new(handler));
    }

    pub fn set_method_handler(
        &self,
        handler: impl Fn(&Message) -> Option<Vec<Value>> + Send + Sync + 'static,
    ) {
        *lock(&self.inner.method_handler) = Some(Box::new(handler));
    }

    pub fn add_match(&self, rule: &str) -> Result<()> {
        let _ = self.call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "AddMatch",
            vec![Value::String(rule.to_owned())],
        )?;
        Ok(())
    }

    pub fn request_name(&self, name: &str) -> Result<u32> {
        let reply = self.call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "RequestName",
            vec![Value::String(name.to_owned()), Value::Uint32(4)], // DO_NOT_QUEUE
        )?;
        Ok(reply.first().and_then(Value::as_u32).unwrap_or(0))
    }

    pub fn send_signal(
        &self,
        path: &str,
        interface: &str,
        member: &str,
        body: Vec<Value>,
    ) -> Result<()> {
        let serial = self.inner.next_serial.fetch_add(1, Ordering::Relaxed);
        let msg = Message {
            msg_type: MSG_SIGNAL,
            flags: 0,
            serial,
            path: Some(path.to_owned()),
            interface: Some(interface.to_owned()),
            member: Some(member.to_owned()),
            error_name: None,
            reply_serial: None,
            destination: None,
            sender: None,
            body,
        };
        send_raw(&self.inner, &msg)
    }

    pub fn call(
        &self,
        destination: &str,
        path: &str,
        interface: &str,
        member: &str,
        body: Vec<Value>,
    ) -> Result<Vec<Value>> {
        self.call_timeout(
            destination,
            path,
            interface,
            member,
            body,
            Duration::from_secs(5),
        )
    }

    pub fn call_timeout(
        &self,
        destination: &str,
        path: &str,
        interface: &str,
        member: &str,
        body: Vec<Value>,
        timeout: Duration,
    ) -> Result<Vec<Value>> {
        if self.inner.closed.load(Ordering::Acquire) {
            return Err(DesktopError::Os("D-Bus connection closed".into()));
        }
        let serial = self.inner.next_serial.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        lock(&self.inner.pending).insert(serial, tx);

        let msg = Message {
            msg_type: MSG_METHOD_CALL,
            flags: 0,
            serial,
            path: Some(path.to_owned()),
            interface: Some(interface.to_owned()),
            member: Some(member.to_owned()),
            error_name: None,
            reply_serial: None,
            destination: Some(destination.to_owned()),
            sender: None,
            body,
        };
        if let Err(err) = send_raw(&self.inner, &msg) {
            lock(&self.inner.pending).remove(&serial);
            return Err(err);
        }
        let reply = rx.recv_timeout(timeout).map_err(|_| {
            lock(&self.inner.pending).remove(&serial);
            DesktopError::Os(format!("D-Bus call {interface}.{member} timed out"))
        })??;
        if reply.msg_type == MSG_ERROR {
            let name = reply
                .error_name
                .unwrap_or_else(|| "org.freedesktop.DBus.Error".into());
            let detail = reply
                .body
                .first()
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            return Err(DesktopError::Protocol(format!("{name}: {detail}")));
        }
        Ok(reply.body)
    }

    pub fn close(&self) {
        self.inner.closed.store(true, Ordering::Release);
        let _ = lock(&self.inner.writer).shutdown(Shutdown::Both);
    }
}

fn send_raw(inner: &Inner, msg: &Message) -> Result<()> {
    let bytes = msg.encode()?;
    let mut writer = lock(&inner.writer);
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}

fn reader_loop(mut stream: UnixStream, inner: Arc<Inner>) {
    let mut prefix = [0u8; 16];
    loop {
        if stream.read_exact(&mut prefix).is_err() {
            break;
        }
        let body_len = u32::from_le_bytes([prefix[4], prefix[5], prefix[6], prefix[7]]) as usize;
        let hdr_arr_len =
            u32::from_le_bytes([prefix[12], prefix[13], prefix[14], prefix[15]]) as usize;
        let hdr_padded = (hdr_arr_len + 7) & !7;
        // Guard against malformed huge lengths on the wire.
        if hdr_padded > 16 * 1024 * 1024 || body_len > 64 * 1024 * 1024 {
            break;
        }
        let mut rest_hdr = vec![0u8; hdr_padded];
        let mut body = vec![0u8; body_len];
        if stream.read_exact(&mut rest_hdr).is_err() || stream.read_exact(&mut body).is_err() {
            break;
        }
        let Ok(msg) = Message::decode(&prefix, &rest_hdr, &body) else {
            continue;
        };
        match msg.msg_type {
            MSG_METHOD_RETURN | MSG_ERROR => {
                if let Some(reply_to) = msg.reply_serial
                    && let Some(tx) = lock(&inner.pending).remove(&reply_to)
                {
                    let _ = tx.send(Ok(msg));
                }
            }
            MSG_SIGNAL => {
                let handlers = lock(&inner.signal_handlers);
                for h in handlers.iter() {
                    h(&msg);
                }
            }
            MSG_METHOD_CALL => {
                let reply_body = lock(&inner.method_handler).as_ref().and_then(|h| h(&msg));
                let serial = inner.next_serial.fetch_add(1, Ordering::Relaxed);
                let reply = match reply_body {
                    Some(body) => Message {
                        msg_type: MSG_METHOD_RETURN,
                        flags: 1, // NO_REPLY_EXPECTED
                        serial,
                        path: None,
                        interface: None,
                        member: None,
                        error_name: None,
                        reply_serial: Some(msg.serial),
                        destination: msg.sender.clone(),
                        sender: None,
                        body,
                    },
                    None => Message {
                        msg_type: MSG_ERROR,
                        flags: 1,
                        serial,
                        path: None,
                        interface: None,
                        member: None,
                        error_name: Some("org.freedesktop.DBus.Error.UnknownMethod".into()),
                        reply_serial: Some(msg.serial),
                        destination: msg.sender.clone(),
                        sender: None,
                        body: vec![Value::String(format!(
                            "unknown method {:?}",
                            msg.member.as_deref().unwrap_or("")
                        ))],
                    },
                };
                let _ = send_raw(&inner, &reply);
            }
            _ => {}
        }
    }
    inner.closed.store(true, Ordering::Release);
    let mut pending = lock(&inner.pending);
    for (_, tx) in pending.drain() {
        let _ = tx.send(Err(DesktopError::Os("D-Bus reader exited".into())));
    }
}
