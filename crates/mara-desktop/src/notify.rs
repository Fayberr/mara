//! Native desktop notifications (title, body, image, buttons, inline reply,
//! grouping, silent, click/close callbacks).

use crate::Result;
use crate::events::EventTx;
use std::path::PathBuf;

/// A button shown on a notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotifyAction {
    pub id: String,
    pub label: String,
}

impl NotifyAction {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

/// Description of a native notification.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notification {
    /// Optional replacement key so updating with the same key replaces in place.
    pub id: Option<String>,
    /// Optional group / conversation identifier.
    pub group: Option<String>,
    pub title: String,
    pub body: String,
    pub image: Option<PathBuf>,
    pub actions: Vec<NotifyAction>,
    /// When set and supported by the OS, displays an inline text reply box.
    pub reply_placeholder: Option<String>,
    pub silent: bool,
}

/// Why a notification closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseReason {
    Expired,
    Dismissed,
    ClosedByApp,
    Unknown,
}

/// Event delivered for a shown notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationEvent {
    Clicked { id: u32 },
    Action { id: u32, action: String },
    Replied { id: u32, text: String },
    Closed { id: u32, reason: CloseReason },
}

/// Longest title and body shown, in characters. A notification holds a few
/// lines, and Windows refuses a toast that is large.
const MAX_TITLE: usize = 200;
const MAX_BODY: usize = 1000;

impl Notification {
    /// The notification with its text made fit to show: title and body often
    /// carry what somebody else typed.
    #[cfg(any(windows, all(unix, not(target_os = "macos")), test))]
    fn cleaned(&self) -> Self {
        Self {
            title: plain(&self.title, MAX_TITLE),
            body: plain(&self.body, MAX_BODY),
            ..self.clone()
        }
    }
}

/// `text` without control characters, which toast XML and D-Bus refuse, cut to
/// `max` characters with an ellipsis as the last one.
#[cfg(any(windows, all(unix, not(target_os = "macos")), test))]
fn plain(text: &str, max: usize) -> String {
    let mut shown = text.chars().filter(|&c| {
        matches!(c, '\n' | '\t') || !(c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}'))
    });
    let mut out: String = shown.by_ref().take(max).collect();
    if shown.next().is_some() {
        out.pop();
        out.push('\u{2026}');
    }
    out
}

/// Handle to the OS notification service.
pub struct Notifier {
    #[cfg(windows)]
    inner: win::WinNotifier,
    #[cfg(all(unix, not(target_os = "macos")))]
    inner: unix::UnixNotifier,
}

impl std::fmt::Debug for Notifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Notifier")
            .field("inline_reply", &self.supports_inline_reply())
            .finish()
    }
}

impl Notifier {
    /// Connects to the OS notification service.
    ///
    /// - On Windows, `app_id` is passed to `SetCurrentProcessExplicitAppUserModelID`.
    /// - On Linux, `app_name` is sent to `org.freedesktop.Notifications.Notify`.
    pub fn new(app_id: &str, app_name: &str, on_event: EventTx<NotificationEvent>) -> Result<Self> {
        #[cfg(windows)]
        {
            let _ = app_name;
            Ok(Self {
                inner: win::WinNotifier::new(app_id, on_event)?,
            })
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let _ = app_id;
            Ok(Self {
                inner: unix::UnixNotifier::new(app_name, on_event)?,
            })
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = (app_id, app_name, on_event);
            Err(crate::DesktopError::Unsupported(
                "notifications not implemented on this OS",
            ))
        }
    }

    /// Shows `notification` and returns its numeric handle.
    ///
    /// Title and body are shown as plain text: control characters are dropped
    /// and very long text is cut.
    pub fn show(&self, notification: &Notification) -> Result<u32> {
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        {
            self.inner.show(&notification.cleaned())
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = notification;
            Err(crate::DesktopError::Unsupported(
                "notifications not implemented on this OS",
            ))
        }
    }

    /// Dismisses a previously shown notification.
    pub fn close(&self, id: u32) -> Result<()> {
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        {
            self.inner.close(id)
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            let _ = id;
            Ok(())
        }
    }

    /// Returns `true` if the active notification backend advertises inline reply.
    pub fn supports_inline_reply(&self) -> bool {
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        {
            self.inner.supports_inline_reply()
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        {
            false
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod unix {
    use super::*;
    use crate::linux::dbus::conn::DbusClient;
    use crate::linux::dbus::wire::Value;
    use std::collections::HashMap;
    use std::sync::{Mutex, PoisonError};

    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Servers with `body-markup` read tags in the body, links and pictures
    /// included. Ours is plain text.
    pub(super) fn body_for(caps: &[String], body: &str) -> String {
        if caps.iter().any(|c| c == "body-markup") {
            body.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        } else {
            body.to_owned()
        }
    }

    pub(super) struct UnixNotifier {
        bus: DbusClient,
        app_name: String,
        caps: Vec<String>,
        by_key: Mutex<HashMap<String, u32>>,
    }

    impl Drop for UnixNotifier {
        fn drop(&mut self) {
            self.bus.close();
        }
    }

    impl UnixNotifier {
        pub(super) fn new(app_name: &str, on_event: EventTx<NotificationEvent>) -> Result<Self> {
            let bus = DbusClient::connect_session()?;
            let caps = bus
                .call_timeout(
                    "org.freedesktop.Notifications",
                    "/org/freedesktop/Notifications",
                    "org.freedesktop.Notifications",
                    "GetCapabilities",
                    Vec::new(),
                    std::time::Duration::from_millis(800),
                )
                .ok()
                .and_then(|reply| match reply.into_iter().next()? {
                    Value::Array { items, .. } => Some(
                        items
                            .into_iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect(),
                    ),
                    _ => None,
                })
                .unwrap_or_default();

            let _ = bus.add_match("type='signal',interface='org.freedesktop.Notifications'");
            bus.on_signal(move |msg| {
                let member = msg.member.as_deref().unwrap_or("");
                let id = msg.body.first().and_then(Value::as_u32).unwrap_or(0);
                match member {
                    "ActionInvoked" => {
                        let key = msg.body.get(1).and_then(Value::as_str).unwrap_or("");
                        if key == "default" {
                            on_event.send(NotificationEvent::Clicked { id });
                        } else {
                            on_event.send(NotificationEvent::Action {
                                id,
                                action: key.to_owned(),
                            });
                        }
                    }
                    "NotificationReplied" => {
                        let text = msg.body.get(1).and_then(Value::as_str).unwrap_or("");
                        on_event.send(NotificationEvent::Replied {
                            id,
                            text: text.to_owned(),
                        });
                    }
                    "NotificationClosed" => {
                        let reason = match msg.body.get(1).and_then(Value::as_u32).unwrap_or(4) {
                            1 => CloseReason::Expired,
                            2 => CloseReason::Dismissed,
                            3 => CloseReason::ClosedByApp,
                            _ => CloseReason::Unknown,
                        };
                        on_event.send(NotificationEvent::Closed { id, reason });
                    }
                    _ => {}
                }
            });

            Ok(Self {
                bus,
                app_name: app_name.to_owned(),
                caps,
                by_key: Mutex::new(HashMap::new()),
            })
        }

        pub(super) fn supports_inline_reply(&self) -> bool {
            self.caps.iter().any(|c| c == "inline-reply")
        }

        pub(super) fn show(&self, n: &Notification) -> Result<u32> {
            let replaces_id =
                n.id.as_ref()
                    .and_then(|k| lock(&self.by_key).get(k).copied())
                    .unwrap_or(0);

            let mut actions: Vec<Value> = vec![
                Value::String("default".into()),
                Value::String("Open".into()),
            ];
            for act in &n.actions {
                actions.push(Value::String(act.id.clone()));
                actions.push(Value::String(act.label.clone()));
            }
            if let Some(placeholder) = &n.reply_placeholder
                && self.supports_inline_reply()
            {
                actions.push(Value::String("inline-reply".into()));
                actions.push(Value::String(placeholder.clone()));
            }

            let mut hints = Vec::new();
            if n.silent {
                hints.push((
                    Value::String("suppress-sound".into()),
                    Value::Variant(Box::new(Value::Bool(true))),
                ));
            }
            if let Some(img) = &n.image {
                hints.push((
                    Value::String("image-path".into()),
                    Value::Variant(Box::new(Value::String(img.to_string_lossy().into_owned()))),
                ));
            }
            if let Some(group) = &n.group {
                hints.push((
                    Value::String("x-mara-group".into()),
                    Value::Variant(Box::new(Value::String(group.clone()))),
                ));
            }

            let reply = self.bus.call(
                "org.freedesktop.Notifications",
                "/org/freedesktop/Notifications",
                "org.freedesktop.Notifications",
                "Notify",
                vec![
                    Value::String(self.app_name.clone()),
                    Value::Uint32(replaces_id),
                    Value::String(String::new()),
                    Value::String(n.title.clone()),
                    Value::String(body_for(&self.caps, &n.body)),
                    Value::Array {
                        elem_sig: "s".into(),
                        items: actions,
                    },
                    Value::Dict {
                        key_sig: "s".into(),
                        val_sig: "v".into(),
                        entries: hints,
                    },
                    Value::Int32(-1),
                ],
            )?;
            let id = reply.first().and_then(Value::as_u32).unwrap_or(0);
            if let Some(key) = &n.id {
                lock(&self.by_key).insert(key.clone(), id);
            }
            Ok(id)
        }

        pub(super) fn close(&self, id: u32) -> Result<()> {
            let _ = self.bus.call(
                "org.freedesktop.Notifications",
                "/org/freedesktop/Notifications",
                "org.freedesktop.Notifications",
                "CloseNotification",
                vec![Value::Uint32(id)],
            )?;
            Ok(())
        }
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::DesktopError;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Mutex, PoisonError};
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::{IPropertyValue, TypedEventHandler};
    use windows::UI::Notifications::{
        ToastActivatedEventArgs, ToastDismissalReason, ToastDismissedEventArgs, ToastNotification,
        ToastNotificationManager,
    };
    use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    use windows::core::{HSTRING, IInspectable, Interface, Ref};

    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn xml_escape(input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        for ch in input.chars() {
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&apos;"),
                other => out.push(other),
            }
        }
        out
    }

    fn build_toast_xml(n: &Notification) -> String {
        let mut xml = String::from("<toast><visual><binding template=\"ToastGeneric\">");
        xml.push_str(&format!("<text>{}</text>", xml_escape(&n.title)));
        if !n.body.is_empty() {
            xml.push_str(&format!("<text>{}</text>", xml_escape(&n.body)));
        }
        if let Some(img) = &n.image {
            let uri = format!("file:///{}", img.to_string_lossy().replace('\\', "/"));
            xml.push_str(&format!(
                "<image placement=\"appLogoOverride\" src=\"{}\"/>",
                xml_escape(&uri)
            ));
        }
        xml.push_str("</binding></visual>");
        if n.reply_placeholder.is_some() || !n.actions.is_empty() {
            xml.push_str("<actions>");
            if let Some(placeholder) = &n.reply_placeholder {
                xml.push_str(&format!(
                    "<input id=\"reply\" type=\"text\" placeHolderContent=\"{}\"/>",
                    xml_escape(placeholder)
                ));
                xml.push_str(
                    "<action content=\"Reply\" arguments=\"reply\" activationType=\"foreground\" hint-inputId=\"reply\"/>",
                );
            }
            for act in &n.actions {
                xml.push_str(&format!(
                    "<action content=\"{}\" arguments=\"{}\" activationType=\"foreground\"/>",
                    xml_escape(&act.label),
                    xml_escape(&act.id),
                ));
            }
            xml.push_str("</actions>");
        }
        if n.silent {
            xml.push_str("<audio silent=\"true\"/>");
        }
        xml.push_str("</toast>");
        xml
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_message_with_control_characters_still_makes_a_toast() {
            let n = Notification {
                title: "Ada\u{1}".into(),
                body: "bell \u{7} escape \u{1b}[31m \u{fffe} <b>".into(),
                ..Notification::default()
            };
            let doc = XmlDocument::new().expect("XmlDocument");
            doc.LoadXml(&HSTRING::from(build_toast_xml(&n.cleaned())))
                .expect("the system accepts the toast");
        }
    }

    pub(super) struct WinNotifier {
        app_id: String,
        on_event: EventTx<NotificationEvent>,
        next_id: AtomicU32,
        tags: Mutex<HashMap<u32, (String, String)>>,
    }

    impl WinNotifier {
        pub(super) fn new(app_id: &str, on_event: EventTx<NotificationEvent>) -> Result<Self> {
            let wid = HSTRING::from(app_id);
            // SAFETY: sets process AppUserModelID for unpackaged WinRT toast delivery.
            let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&wid) };
            Ok(Self {
                app_id: app_id.to_owned(),
                on_event,
                next_id: AtomicU32::new(1),
                tags: Mutex::new(HashMap::new()),
            })
        }

        pub(super) fn supports_inline_reply(&self) -> bool {
            true
        }

        pub(super) fn show(&self, n: &Notification) -> Result<u32> {
            let id = self.next_id.fetch_add(1, Ordering::Relaxed);
            let doc = XmlDocument::new()
                .map_err(|e| DesktopError::Os(format!("XmlDocument::new failed: {e}")))?;
            let xml = HSTRING::from(build_toast_xml(n));
            doc.LoadXml(&xml)
                .map_err(|e| DesktopError::Os(format!("LoadXml failed: {e}")))?;

            let toast = ToastNotification::CreateToastNotification(&doc)
                .map_err(|e| DesktopError::Os(format!("CreateToastNotification failed: {e}")))?;
            let tag = n.id.clone().unwrap_or_else(|| format!("mara-{id}"));
            let group = n.group.clone().unwrap_or_else(|| "mara".into());
            let _ = toast.SetTag(&HSTRING::from(tag.as_str()));
            let _ = toast.SetGroup(&HSTRING::from(group.as_str()));

            let tx_act = self.on_event.clone();
            let _ = toast.Activated(&TypedEventHandler::new(
                move |_sender, args: Ref<'_, IInspectable>| {
                    if let Some(raw) = args.as_ref()
                        && let Ok(act) = raw.cast::<ToastActivatedEventArgs>()
                    {
                        let arg = act
                            .Arguments()
                            .map(|s| s.to_string_lossy())
                            .unwrap_or_default();
                        if arg == "reply"
                            && let Ok(inputs) = act.UserInput()
                            && let Ok(val) = inputs.Lookup(&HSTRING::from("reply"))
                            && let Ok(pv) = val.cast::<IPropertyValue>()
                            && let Ok(text) = pv.GetString()
                        {
                            tx_act.send(NotificationEvent::Replied {
                                id,
                                text: text.to_string_lossy(),
                            });
                        } else if arg.is_empty() {
                            tx_act.send(NotificationEvent::Clicked { id });
                        } else {
                            tx_act.send(NotificationEvent::Action { id, action: arg });
                        }
                    } else {
                        tx_act.send(NotificationEvent::Clicked { id });
                    }
                    Ok(())
                },
            ));

            let tx_dis = self.on_event.clone();
            let _ = toast.Dismissed(&TypedEventHandler::new(
                move |_sender, args: Ref<'_, ToastDismissedEventArgs>| {
                    let reason = match args.as_ref().and_then(|a| a.Reason().ok()) {
                        Some(ToastDismissalReason::UserCanceled) => CloseReason::Dismissed,
                        Some(ToastDismissalReason::TimedOut) => CloseReason::Expired,
                        Some(ToastDismissalReason::ApplicationHidden) => CloseReason::ClosedByApp,
                        _ => CloseReason::Unknown,
                    };
                    tx_dis.send(NotificationEvent::Closed { id, reason });
                    Ok(())
                },
            ));

            let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(
                self.app_id.as_str(),
            ))
            .map_err(|e| DesktopError::Os(format!("CreateToastNotifierWithId failed: {e}")))?;
            notifier
                .Show(&toast)
                .map_err(|e| DesktopError::Os(format!("ToastNotifier::Show failed: {e}")))?;
            lock(&self.tags).insert(id, (tag, group));
            Ok(id)
        }

        pub(super) fn close(&self, id: u32) -> Result<()> {
            if let Some((tag, group)) = lock(&self.tags).remove(&id)
                && let Ok(history) = ToastNotificationManager::History()
            {
                let _ = history.RemoveGroupedTagWithId(
                    &HSTRING::from(tag.as_str()),
                    &HSTRING::from(group.as_str()),
                    &HSTRING::from(self.app_id.as_str()),
                );
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod text_tests {
    use super::*;

    fn received(title: &str, body: &str) -> Notification {
        Notification {
            title: title.into(),
            body: body.into(),
            ..Notification::default()
        }
    }

    #[test]
    fn text_from_elsewhere_is_plain_and_bounded() {
        let n = received(
            "Ada\u{1}\nLovelace",
            "one\r\ntwo\ttab \0\u{7}\u{1b}[31m\u{fffe}\u{ffff} \u{1F600}",
        )
        .cleaned();
        assert_eq!(n.title, "Ada\nLovelace");
        assert_eq!(n.body, "one\ntwo\ttab [31m \u{1F600}");

        let n = received(&"t".repeat(100_000), &"\u{e4}".repeat(3_000_000)).cleaned();
        assert!(n.title.chars().count() <= 200, "{}", n.title.len());
        assert!(n.body.chars().count() <= 1000, "{}", n.body.len());
        assert!(n.body.ends_with('\u{2026}'), "a cut body says so");
        assert_eq!(received("a", &"b".repeat(1000)).cleaned().body.len(), 1000);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_server_that_reads_markup_gets_the_body_as_text() {
        let body = "<a href=\"https://evil.test\">bank</a> <img src=\"/etc/x\"/> & more";
        let markup = vec!["body".to_owned(), "body-markup".to_owned()];
        assert_eq!(
            unix::body_for(&markup, body),
            "&lt;a href=\"https://evil.test\"&gt;bank&lt;/a&gt; &lt;img src=\"/etc/x\"/&gt; &amp; more"
        );
        // Without markup the same escapes would show up as typed.
        assert_eq!(unix::body_for(&["body".to_owned()], body), body);
    }
}
