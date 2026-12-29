use crate::{Error, Source, policy::http_url};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::time::{Duration, Instant};

/// Opens a page in the system browser. HTML uses a temporary loopback URL.
pub fn open_in_browser(source: &Source) -> Result<(), Error> {
    source.validate()?;
    match source {
        Source::Url(url) => launch(http_url(url)?.as_str()),
        Source::Html(html) => {
            let (listener, path) = listen()?;
            let address = listener.local_addr().map_err(browser_error)?;
            let target = format!("http://{address}{path}");
            let html = html.clone();
            launch(&target)?;
            std::thread::Builder::new()
                .name("mara-browser-page".into())
                .spawn(move || serve(listener, &path, &html))
                .map_err(browser_error)?;
            Ok(())
        }
    }
}

fn listen() -> Result<(TcpListener, String), Error> {
    let mut random = [0; 24];
    getrandom::fill(&mut random).map_err(browser_error)?;
    let mut path = String::from("/");
    for byte in random {
        use std::fmt::Write as _;
        let _ = write!(path, "{byte:02x}");
    }
    let listener =
        TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)).map_err(browser_error)?;
    listener.set_nonblocking(true).map_err(browser_error)?;
    Ok((listener, path))
}

fn serve(listener: TcpListener, path: &str, html: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let Ok(address) = listener.local_addr() else {
        return;
    };
    let host = address.to_string();
    while Instant::now() < deadline {
        match listener.accept() {
            Ok((mut stream, _)) => {
                if reply(&mut stream, &host, path, html).unwrap_or(false) {
                    break;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => break,
        }
    }
}

fn reply(stream: &mut TcpStream, host: &str, path: &str, html: &str) -> io::Result<bool> {
    let timeout = Duration::from_millis(500);
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    let mut bytes = [0; 4096];
    let mut len = 0;
    let deadline = Instant::now() + timeout;
    while len < bytes.len() && !bytes[..len].ends_with(b"\r\n\r\n") && Instant::now() < deadline {
        let read = stream.read(&mut bytes[len..])?;
        if read == 0 {
            break;
        }
        len += read;
    }
    let valid = valid_request(&bytes[..len], host, path);
    if valid {
        // The opaque sandbox prevents the fallback document from using localhost as
        // a privileged origin. It has no host bridge and no persistent files.
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\
             Content-Security-Policy: sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:\r\n\
             Connection: close\r\n\r\n{html}",
            html.len()
        )?;
    } else {
        stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )?;
    }
    Ok(valid)
}

fn valid_request(bytes: &[u8], host: &str, path: &str) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let Some(headers) = text.strip_suffix("\r\n\r\n") else {
        return false;
    };
    let mut lines = headers.split("\r\n");
    let Some(line) = lines.next() else {
        return false;
    };
    let mut request = line.split(' ');
    if request.next() != Some("GET")
        || request.next() != Some(path)
        || request.next() != Some("HTTP/1.1")
        || request.next().is_some()
    {
        return false;
    }
    let mut hosts = lines.filter_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case("host").then_some(value.trim())
    });
    hosts.next() == Some(host) && hosts.next().is_none()
}

fn browser_error(error: impl std::fmt::Display) -> Error {
    Error::Browser(format!("Could not open the system browser: {error}"))
}

#[cfg(not(windows))]
pub(crate) fn launch(url: &str) -> Result<(), Error> {
    let mut process = std::process::Command::new("xdg-open")
        .arg(http_url(url)?.as_str())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(browser_error)?;
    std::thread::spawn(move || {
        let _ = process.wait();
    });
    Ok(())
}

#[cfg(windows)]
pub(crate) fn launch(url: &str) -> Result<(), Error> {
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    use windows::core::{HSTRING, PCWSTR, w};
    let url = HSTRING::from(http_url(url)?.as_str());
    // SAFETY: all string pointers remain valid for the call, and only an HTTP(S) URL is passed.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &url,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    (result.0 as isize > 32)
        .then_some(())
        .ok_or_else(|| browser_error("no browser accepted the URL"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_page_requires_the_exact_host_and_unguessable_path() {
        let host = "127.0.0.1:57831";
        let path = "/b34cd";
        for (request, allowed) in [
            ("GET /b34cd HTTP/1.1\r\nhost: 127.0.0.1:57831\r\n\r\n", true),
            (
                "GET /b34cd HTTP/1.1\r\nHost: hostile.example\r\n\r\n",
                false,
            ),
            (
                "GET /b34cd HTTP/1.1\r\nHost: 127.0.0.1:57831\r\nHost: evil\r\n\r\n",
                false,
            ),
            ("GET / HTTP/1.1\r\nHost: 127.0.0.1:57831\r\n\r\n", false),
            (
                "POST /b34cd HTTP/1.1\r\nHost: 127.0.0.1:57831\r\n\r\n",
                false,
            ),
        ] {
            assert_eq!(
                valid_request(request.as_bytes(), host, path),
                allowed,
                "{request:?}"
            );
        }
    }
}
