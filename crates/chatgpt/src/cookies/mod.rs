//! Reads the chatgpt.com session cookie from a supported local browser.
//!
//! Ported from the TS CLI's `src/auth/browser-cookies.ts` @ 1b8c950.

mod chromium;
mod firefox;
mod linux;
mod platform;
mod safari;

use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};

use crate::http::Secret;

use chromium::{
    ChromiumBrowser, Encryption, chromium_profiles, keychain_password, read_chromium_cookies,
};
use firefox::{firefox_profiles, linux_firefox_profiles, read_firefox_cookies};
use platform::Platform;
use safari::read_safari_cookies;

pub const CHATGPT_HOST: &str = "chatgpt.com";
pub const SESSION_COOKIE: &str = "__Secure-next-auth.session-token";

#[derive(Clone, PartialEq, Eq)]
pub struct BrowserCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
}

impl fmt::Debug for BrowserCookie {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BrowserCookie")
            .field("name", &self.name)
            .field("value", &"<redacted>")
            .field("domain", &self.domain)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Browser {
    Dia,
    Chrome,
    Safari,
    Firefox,
    Arc,
    Brave,
    Edge,
    Chromium,
}

impl Browser {
    #[cfg(target_os = "macos")]
    pub const ALL: [Browser; 7] = platform::MACOS_BROWSERS;
    #[cfg(target_os = "linux")]
    pub const ALL: [Browser; 5] = platform::LINUX_BROWSERS;
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    pub const ALL: [Browser; 0] = [];

    pub fn name(self) -> &'static str {
        match self {
            Browser::Dia => "dia",
            Browser::Chrome => "chrome",
            Browser::Safari => "safari",
            Browser::Firefox => "firefox",
            Browser::Arc => "arc",
            Browser::Brave => "brave",
            Browser::Edge => "edge",
            Browser::Chromium => "chromium",
        }
    }

    pub fn for_bundle_id(bundle_id: &str) -> Option<Browser> {
        match bundle_id.to_lowercase().as_str() {
            "company.thebrowser.dia" => Some(Browser::Dia),
            "com.google.chrome" => Some(Browser::Chrome),
            "com.apple.safari" => Some(Browser::Safari),
            "org.mozilla.firefox" => Some(Browser::Firefox),
            "company.thebrowser.browser" => Some(Browser::Arc),
            "com.brave.browser" => Some(Browser::Brave),
            "com.microsoft.edgemac" => Some(Browser::Edge),
            _ => None,
        }
    }

    fn chromium(self, platform: Platform) -> Option<ChromiumBrowser> {
        let (directory, secret) = match (platform, self) {
            (Platform::MacOs, Browser::Dia) => ("Dia/User Data", "Dia Safe Storage"),
            (Platform::MacOs, Browser::Chrome) => ("Google/Chrome", "Chrome Safe Storage"),
            (Platform::MacOs, Browser::Arc) => ("Arc/User Data", "Arc Safe Storage"),
            (Platform::MacOs, Browser::Brave) => {
                ("BraveSoftware/Brave-Browser", "Brave Safe Storage")
            }
            (Platform::MacOs, Browser::Edge) => ("Microsoft Edge", "Microsoft Edge Safe Storage"),
            (Platform::Linux, Browser::Chromium) => ("chromium", "chromium"),
            (Platform::Linux, Browser::Chrome) => ("google-chrome", "chrome"),
            (Platform::Linux, Browser::Brave) => ("BraveSoftware/Brave-Browser", "brave"),
            // Edge keeps Chromium's own names for its secret.
            (Platform::Linux, Browser::Edge) => ("microsoft-edge", "chromium"),
            _ => return None,
        };
        Some(ChromiumBrowser { directory, secret })
    }
}

impl fmt::Display for Browser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Browser {
    type Err = CookieError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Platform::current().select(name)
    }
}

fn browser_list() -> String {
    Browser::ALL.map(Browser::name).join(", ")
}

fn no_default_browser_message() -> String {
    if Platform::current() == Platform::MacOs {
        format!(
            "Could not identify your macOS default browser. Choose one with --browser: {}.",
            browser_list()
        )
    } else {
        format!(
            "Could not identify a supported default browser. Choose one with --browser: {}.",
            browser_list()
        )
    }
}

fn access_denied_message(browser: Browser, path: &Path, macos: bool) -> String {
    if macos {
        format!(
            "macOS blocked access to {browser} data at {}. Grant your terminal (or the app that started the chatgpt daemon) access to {browser} data or Full Disk Access in System Settings, run `chatgpt daemon stop`, and retry.",
            path.display()
        )
    } else {
        format!(
            "Permission denied reading {browser} data at {}. Check permissions and retry, or use --browser to select another browser.",
            path.display()
        )
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CookieError {
    #[error("Browser session reading supports macOS and Linux.")]
    UnsupportedPlatform,
    #[error("--profile requires --browser (or CHATGPT_BROWSER).")]
    ProfileWithoutBrowser,
    #[error("Unsupported browser \"{0}\". Choose {list}.", list = browser_list())]
    UnsupportedBrowser(String),
    #[error("{message}", message = no_default_browser_message())]
    NoDefaultBrowser,
    #[error(
        "Could not read the browser's Safe Storage key with secret-tool: {0}. Run from your desktop session with its Secret Service keyring unlocked; install secret-tool if missing."
    )]
    SecretService(&'static str),
    #[error("Safari does not have selectable cookie profiles.")]
    SafariProfile,
    #[error("Profile \"{profile}\" was not found in {browser}. Available profiles: {available}.")]
    ProfileNotFound {
        browser: Browser,
        profile: String,
        available: String,
    },
    #[error(
        "No ChatGPT session in {browser}{profile}. Log in to chatgpt.com there and retry, or use --browser and --profile to select another session.",
        profile = profile.as_ref().map(|p| format!(" profile \"{p}\"")).unwrap_or_default()
    )]
    NoSession {
        browser: Browser,
        profile: Option<String>,
    },
    #[error(
        "Could not read \"{service}\" from the Keychain. Allow access when macOS prompts.\n{detail}"
    )]
    Keychain { service: String, detail: String },
    #[error("Unsupported cookie encryption version \"{0}\"")]
    UnsupportedEncryption(String),
    #[error("Could not decrypt a cookie: {0}")]
    Decrypt(&'static str),
    #[error(
        "macOS blocked access to Safari cookies. Grant Full Disk Access to your terminal, then retry."
    )]
    SafariAccessDenied,
    #[error(
        "{message}",
        message = access_denied_message(*browser, path, *macos)
    )]
    BrowserAccessDenied {
        browser: Browser,
        path: PathBuf,
        macos: bool,
    },
    #[error("{0}")]
    InvalidSafariFile(&'static str),
    #[error("Could not read cookies from {path}: {source}")]
    Sqlite {
        path: PathBuf,
        source: rusqlite::Error,
    },
    #[error("Could not read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

#[derive(Debug, Clone, Default)]
pub struct BrowserSelection {
    pub browser: Option<String>,
    pub profile: Option<String>,
}

impl BrowserSelection {
    /// Fills unset fields from `CHATGPT_BROWSER` and `CHATGPT_BROWSER_PROFILE`, as the TS CLI does.
    pub fn with_env_defaults(self) -> Self {
        let env = |name| {
            std::env::var(name)
                .ok()
                .filter(|value: &String| !value.is_empty())
        };
        BrowserSelection {
            browser: self.browser.or_else(|| env("CHATGPT_BROWSER")),
            profile: self.profile.or_else(|| env("CHATGPT_BROWSER_PROFILE")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct BrowserSession {
    pub browser: Browser,
    pub profile: Option<String>,
    pub cookies: Vec<BrowserCookie>,
}

impl BrowserSession {
    /// Where the session came from, for messages: `dia profile "Default"`.
    pub fn source(&self) -> String {
        match &self.profile {
            Some(profile) => format!("{} profile \"{profile}\"", self.browser),
            None => self.browser.to_string(),
        }
    }

    /// Every chatgpt.com cookie, the way the browser would send them.
    pub fn cookie_header(&self) -> String {
        self.cookies
            .iter()
            .map(|cookie| format!("{}={}", cookie.name, cookie.value))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// The session token, with `.0`, `.1`, … chunks joined in numeric order.
    pub fn session_token(&self) -> Option<SessionToken> {
        join_session_token(&self.cookies)
    }
}

/// The joined session-token value. Debug never prints it.
#[derive(Debug, Clone)]
pub struct SessionToken {
    pub value: Secret,
    pub chunks: usize,
}

/// NextAuth splits a session token over 4 KB into `<name>.0`, `<name>.1`, ….
/// An unsplit cookie wins; otherwise the chunks join in index order.
pub fn join_session_token(cookies: &[BrowserCookie]) -> Option<SessionToken> {
    if let Some(whole) = cookies.iter().find(|cookie| cookie.name == SESSION_COOKIE) {
        return Some(SessionToken {
            value: Secret::new(whole.value.clone()),
            chunks: 1,
        });
    }
    let mut chunks: Vec<(u32, &str)> = cookies
        .iter()
        .filter_map(|cookie| {
            let index = cookie
                .name
                .strip_prefix(SESSION_COOKIE)?
                .strip_prefix('.')?;
            Some((index.parse().ok()?, cookie.value.as_str()))
        })
        .collect();
    if chunks.is_empty() {
        return None;
    }
    chunks.sort_by_key(|(index, _)| *index);
    Some(SessionToken {
        value: Secret::new(chunks.iter().map(|(_, value)| *value).collect()),
        chunks: chunks.len(),
    })
}

/// The whole session-token cookie or one of its `.N` chunks.
fn is_session_cookie_name(name: &str) -> bool {
    match name.strip_prefix(SESSION_COOKIE) {
        Some("") => true,
        Some(suffix) => suffix
            .strip_prefix('.')
            .is_some_and(|index| !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit())),
        None => false,
    }
}

fn has_session_cookie(cookies: &[BrowserCookie]) -> bool {
    cookies
        .iter()
        .any(|cookie| is_session_cookie_name(&cookie.name))
}

/// Opens a browser's cookie DB read-only. A read-only connection still sees
/// uncheckpointed WAL writes from a running browser; the busy timeout rides
/// out its checkpoints.
fn open_cookie_db(path: &Path) -> Result<Connection, CookieError> {
    let sqlite_error = |source| CookieError::Sqlite {
        path: path.to_owned(),
        source,
    };
    let db = match Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(db) => db,
        Err(source) => {
            if let Err(io) = std::fs::File::open(path)
                && io.kind() == std::io::ErrorKind::PermissionDenied
            {
                return Err(CookieError::Io {
                    path: path.to_owned(),
                    source: io,
                });
            }
            return Err(sqlite_error(source));
        }
    };
    db.busy_timeout(Duration::from_secs(5))
        .map_err(sqlite_error)?;
    Ok(db)
}

/// Returns the first existing candidate path, propagating permission and I/O errors.
fn find_cookie_file(candidates: &[PathBuf]) -> Result<Option<PathBuf>, CookieError> {
    for path in candidates {
        match path.try_exists() {
            Ok(true) => return Ok(Some(path.clone())),
            Ok(false) => continue,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                continue;
            }
            Err(source) => {
                return Err(CookieError::Io {
                    path: path.clone(),
                    source,
                });
            }
        }
    }
    Ok(None)
}

/// Names of the directories directly under `root`; empty if `root` does not exist.
fn subdirectories(root: &Path) -> Result<Vec<String>, std::io::Error> {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    Ok(entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect())
}

fn map_browser_io_error(
    browser: Browser,
    path: &Path,
    platform: Platform,
    source: std::io::Error,
) -> CookieError {
    if source.kind() == std::io::ErrorKind::PermissionDenied {
        CookieError::BrowserAccessDenied {
            browser,
            path: path.to_owned(),
            macos: platform == Platform::MacOs,
        }
    } else {
        CookieError::Io {
            path: path.to_owned(),
            source,
        }
    }
}

fn classify_access_denied(error: CookieError, browser: Browser, platform: Platform) -> CookieError {
    match error {
        CookieError::Io { path, source }
            if source.kind() == std::io::ErrorKind::PermissionDenied =>
        {
            CookieError::BrowserAccessDenied {
                browser,
                path,
                macos: platform == Platform::MacOs,
            }
        }
        other => other,
    }
}

/// Time since 1970; a clock before 1970 counts as 1970.
fn unix_now() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

/// The supported browser registered as the system HTTPS handler.
pub fn default_browser(home: &Path) -> Option<Browser> {
    match Platform::current() {
        Platform::MacOs => platform::macos_default_browser(home),
        Platform::Linux => linux::default_browser(),
        Platform::Unsupported => None,
    }
}

/// Reads the session from the requested browser, or the default one.
///
/// It never falls back to another browser: that could silently switch accounts.
pub fn read_browser_session(
    selection: &BrowserSelection,
    home: &Path,
    preferred: Option<Browser>,
) -> Result<BrowserSession, CookieError> {
    if Platform::current() == Platform::Unsupported {
        return Err(CookieError::UnsupportedPlatform);
    }
    let config_home = std::env::var_os("XDG_CONFIG_HOME");
    let read_password = if Platform::current() == Platform::Linux {
        &linux::keyring_password as &dyn Fn(&str) -> Result<String, CookieError>
    } else {
        &keychain_password
    };
    read_browser_session_with(
        selection,
        home,
        preferred,
        Platform::current(),
        config_home.as_deref().map(Path::new),
        read_password,
    )
}

fn read_browser_session_with(
    selection: &BrowserSelection,
    home: &Path,
    preferred: Option<Browser>,
    platform: Platform,
    config_home: Option<&Path>,
    read_password: &dyn Fn(&str) -> Result<String, CookieError>,
) -> Result<BrowserSession, CookieError> {
    let profile = selection.profile.clone();
    if profile.is_some() && selection.browser.is_none() {
        return Err(CookieError::ProfileWithoutBrowser);
    }
    let browser = match &selection.browser {
        Some(name) => platform.select(name)?,
        None => preferred.ok_or(CookieError::NoDefaultBrowser)?,
    };
    platform.select(browser.name())?;
    read_from_browser(
        browser,
        profile.as_deref(),
        home,
        platform,
        config_home,
        read_password,
    )?
    .ok_or(CookieError::NoSession { browser, profile })
}

fn read_from_browser(
    browser: Browser,
    profile: Option<&str>,
    home: &Path,
    platform: Platform,
    config_home: Option<&Path>,
    read_password: &dyn Fn(&str) -> Result<String, CookieError>,
) -> Result<Option<BrowserSession>, CookieError> {
    if browser == Browser::Safari {
        if profile.is_some() {
            return Err(CookieError::SafariProfile);
        }
        let cookies = read_safari_cookies(CHATGPT_HOST, home)?;
        return Ok(has_session_cookie(&cookies).then_some(BrowserSession {
            browser,
            profile: None,
            cookies,
        }));
    }
    let chromium = browser.chromium(platform);
    let linux = platform == Platform::Linux;
    let root = match &chromium {
        Some(chromium) if linux => {
            platform::linux_config(home, config_home).join(chromium.directory)
        }
        Some(chromium) => home
            .join("Library/Application Support")
            .join(chromium.directory),
        None if linux => platform::linux_firefox_root(home, config_home),
        None => home.join("Library/Application Support/Firefox/Profiles"),
    };
    let profiles = match chromium {
        Some(_) => chromium_profiles(&root),
        None if linux => linux_firefox_profiles(&root),
        None => firefox_profiles(&root),
    }
    .map_err(|source| map_browser_io_error(browser, &root, platform, source))?;
    let candidates = match profile {
        Some(profile) if !profiles.iter().any(|p| p == profile) => {
            return Err(CookieError::ProfileNotFound {
                browser,
                profile: profile.to_owned(),
                available: if profiles.is_empty() {
                    "none".to_owned()
                } else {
                    profiles.join(", ")
                },
            });
        }
        Some(profile) => vec![profile.to_owned()],
        None => profiles,
    };
    for candidate in candidates {
        let cookies = match &chromium {
            Some(chromium) => read_chromium_cookies(
                &root,
                &candidate,
                if linux {
                    Encryption::Linux(chromium.secret)
                } else {
                    Encryption::MacOs(chromium.secret)
                },
                CHATGPT_HOST,
                read_password,
            ),
            None => read_firefox_cookies(&root.join(&candidate), CHATGPT_HOST),
        }
        .map_err(|error| classify_access_denied(error, browser, platform))?;
        if has_session_cookie(&cookies) {
            return Ok(Some(BrowserSession {
                browser,
                profile: Some(candidate),
                cookies,
            }));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
