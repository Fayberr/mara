use std::fmt;
use url::{Origin as UrlOrigin, Url};

/// An exact HTTP(S) origin, including its effective port.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Origin(UrlOrigin);

impl Origin {
    /// Parses an origin from an HTTP(S) URL. The URL's path is ignored.
    pub fn parse(url: &str) -> Result<Self, Error> {
        Ok(Self(http_url(url)?.origin()))
    }
}

pub(crate) fn http_url(input: &str) -> Result<Url, Error> {
    let url = Url::parse(input).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || input.chars().any(char::is_control)
    {
        return Err(Error::InvalidUrl);
    }
    Ok(url)
}

/// Page to display. Strings passed to `webview` are URLs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Source {
    Url(String),
    Html(String),
}

impl Source {
    /// Displays HTML supplied by the app. Its document has an opaque origin.
    pub fn html(html: impl Into<String>) -> Self {
        Self::Html(html.into())
    }

    pub(crate) fn validate(&self) -> Result<(), Error> {
        match self {
            Self::Url(url) => http_url(url).map(|_| ()),
            Self::Html(html) if html.len() > 2 * 1024 * 1024 || html.contains('\0') => {
                Err(Error::InvalidHtml)
            }
            Self::Html(_) => Ok(()),
        }
    }
}

impl From<&str> for Source {
    fn from(url: &str) -> Self {
        Self::Url(url.into())
    }
}

impl From<String> for Source {
    fn from(url: String) -> Self {
        Self::Url(url)
    }
}

/// Kind of navigation covered by a policy decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationKind {
    Page,
    Frame,
    Popup,
}

/// A browser request passed to the navigation policy.
#[derive(Clone, Copy, Debug)]
pub struct Navigation<'a> {
    pub url: &'a str,
    pub kind: NavigationKind,
    pub user_initiated: bool,
}

/// How to handle an HTTP(S) navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny,
    OpenOutside,
}

/// A permission requested by a web document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Camera,
    Microphone,
    Location,
    Notifications,
    Other,
}

/// A web-view command or setup failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidUrl,
    InvalidHtml,
    Unavailable,
    OriginDenied,
    InvalidMessage,
    Browser(String),
    Runtime(String),
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl => {
                out.write_str("Use an HTTP or HTTPS address without embedded credentials.")
            }
            Self::InvalidHtml => {
                out.write_str("This HTML exceeds the web view limit or contains a null character.")
            }
            Self::Unavailable => out.write_str("An embedded browser is unavailable."),
            Self::OriginDenied => out.write_str("The page origin has no message access."),
            Self::InvalidMessage => {
                out.write_str("The message is too long or contains a null character.")
            }
            Self::Browser(message) | Self::Runtime(message) => out.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

pub(crate) const MAX_MESSAGE: usize = 64 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_origin_normalizes_ports_and_rejects_suffixes() {
        let trusted = Origin::parse("https://Login.Example:443/path").unwrap();
        assert_eq!(Origin::parse("https://login.example"), Ok(trusted.clone()));
        for url in [
            "https://login.example.evil/",
            "https://login.example:444/",
            "http://login.example/",
        ] {
            assert_ne!(Origin::parse(url), Ok(trusted.clone()));
        }
        for url in [
            "file:///C:/Users",
            "javascript:alert(1)",
            "about:blank",
            "data:text/html,test",
            "https://login.example@evil.example/",
            "https://login.\nexample/",
        ] {
            assert_eq!(Origin::parse(url), Err(Error::InvalidUrl));
        }
    }
}
