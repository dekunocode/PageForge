//! Lightweight GitHub Releases update checker for PageForge.
//!
//! Uses Windows native WinHTTP (`winhttp.dll`) and `ShellExecuteW` (`shell32.dll`)
//! with zero additional crates. Because PageForge is distributed as a ZIP archive
//! bundling `pdfium.dll`, this module only checks for newer releases and directs
//! users to the official download page rather than performing self-replacement.

use std::cmp::Ordering;
use std::fmt;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

// ============================================================================
// App-specific update configuration
// ============================================================================
pub const REPO_OWNER: &str = "dekunocode";
pub const REPO_NAME: &str = "PageForge";
pub const FALLBACK_URL: &str = "https://inakabito.net/apps/pageforge/";

// ============================================================================
// Shared protocol & safety constants
// ============================================================================
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
pub const CHECK_TIMEOUT_MS: u32 = 3_000;
const MAX_API_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let without_v = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        let without_build = without_v.split('+').next()?;
        let (core, pre) = match without_build.split_once('-') {
            Some((c, p)) => {
                if p.is_empty() || p.split('.').any(|seg| seg.is_empty()) {
                    return None;
                }
                (c, Some(p.to_string()))
            }
            None => (without_build, None),
        };

        let mut parts = core.split('.');
        let major_s = parts.next()?;
        let minor_s = parts.next()?;
        let patch_s = parts.next()?;
        if parts.next().is_some() {
            return None;
        }
        let parse_num = |s: &str| -> Option<u64> {
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            s.parse::<u64>().ok()
        };

        Some(Self {
            major: parse_num(major_s)?,
            minor: parse_num(minor_s)?,
            patch: parse_num(patch_s)?,
            pre,
        })
    }

    pub fn is_prerelease(&self) -> bool {
        self.pre.is_some()
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.pre {
            Some(pre) => write!(f, "{}.{}.{}-{pre}", self.major, self.minor, self.patch),
            None => write!(f, "{}.{}.{}", self.major, self.minor, self.patch),
        }
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut a_iter = a.split('.');
    let mut b_iter = b.split('.');
    loop {
        match (a_iter.next(), b_iter.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(sa), Some(sb)) => {
                let a_num = sa
                    .bytes()
                    .all(|c| c.is_ascii_digit())
                    .then(|| sa.parse::<u64>().ok())
                    .flatten();
                let b_num = sb
                    .bytes()
                    .all(|c| c.is_ascii_digit())
                    .then(|| sb.parse::<u64>().ok())
                    .flatten();
                let ord = match (a_num, b_num) {
                    (Some(na), Some(nb)) => na.cmp(&nb),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => sa.cmp(sb),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

pub fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn should_auto_check(
    auto_check_updates: bool,
    last_update_check_epoch: u64,
    now_epoch: u64,
) -> bool {
    if !auto_check_updates {
        return false;
    }
    if last_update_check_epoch == 0 {
        return true;
    }
    now_epoch.saturating_sub(last_update_check_epoch) >= CHECK_INTERVAL_SECS
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub release_notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutcome {
    UpToDate,
    UpdateAvailable(UpdateInfo),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    RateLimited,
    HttpStatus(u32),
    Network(String),
    Parse(String),
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    body: String,
}

pub fn latest_release_api_url() -> String {
    format!("https://api.github.com/repos/{REPO_OWNER}/{REPO_NAME}/releases/latest")
}

pub fn parse_release_response(
    json_body: &str,
    current_version: &str,
) -> Result<CheckOutcome, UpdateError> {
    let release: GitHubRelease =
        serde_json::from_str(json_body).map_err(|e| UpdateError::Parse(e.to_string()))?;

    if release.draft || release.prerelease {
        return Ok(CheckOutcome::UpToDate);
    }

    let current = SemVer::parse(current_version)
        .ok_or_else(|| UpdateError::Parse(format!("invalid current version: {current_version}")))?;
    let latest = SemVer::parse(&release.tag_name)
        .ok_or_else(|| UpdateError::Parse(format!("invalid release tag: {}", release.tag_name)))?;

    if latest.is_prerelease() || latest <= current {
        return Ok(CheckOutcome::UpToDate);
    }

    Ok(CheckOutcome::UpdateAvailable(UpdateInfo {
        version: latest.to_string(),
        release_notes: release.body,
    }))
}

/// Checks GitHub Releases `latest` API with a strict 3-second timeout.
pub fn check_latest_release() -> Result<CheckOutcome, UpdateError> {
    let url = latest_release_api_url();
    let headers = [
        ("Accept", "application/vnd.github+json"),
        ("X-GitHub-Api-Version", "2022-11-28"),
    ];
    match http_get_bytes(&url, &headers, CHECK_TIMEOUT_MS, MAX_API_RESPONSE_BYTES)? {
        HttpBytesResponse::Ok(bytes) => {
            let text =
                String::from_utf8(bytes).map_err(|e| UpdateError::Parse(e.to_string()))?;
            parse_release_response(&text, CURRENT_VERSION)
        }
        HttpBytesResponse::Status(404) => Ok(CheckOutcome::UpToDate),
        HttpBytesResponse::Status(403) => Err(UpdateError::RateLimited),
        HttpBytesResponse::Status(code) => Err(UpdateError::HttpStatus(code)),
    }
}

pub fn open_download_page() -> Result<(), String> {
    open_url_in_browser(FALLBACK_URL)
}

pub fn open_url_in_browser(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("only https:// or http:// URLs are allowed".into());
    }
    #[cfg(target_os = "windows")]
    {
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn ShellExecuteW(
                hwnd: isize,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }
        const SW_SHOWNORMAL: i32 = 1;
        let op = to_wide_null("open");
        let target = to_wide_null(url);
        let res = unsafe {
            ShellExecuteW(
                0,
                op.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if res <= 32 {
            return Err(format!("ShellExecuteW failed (code {res})"));
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedHttpsUrl {
    host: String,
    port: u16,
    path_and_query: String,
}

fn parse_https_url(url: &str) -> Result<ParsedHttpsUrl, String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "only HTTPS URLs are allowed".to_string())?;
    if rest.is_empty() || rest.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return Err("URL contains invalid characters".into());
    }
    let (authority, path_and_query) = match rest.find(['/', '?', '#']) {
        Some(idx) => {
            let tail = &rest[idx..];
            let without_frag = tail.split('#').next().unwrap_or("");
            let path = if without_frag.starts_with('/') {
                without_frag.to_string()
            } else {
                format!("/{without_frag}")
            };
            (&rest[..idx], path)
        }
        None => (rest, "/".to_string()),
    };

    if authority.is_empty() || authority.contains('@') {
        return Err("URL host is invalid".into());
    }

    let (host, port) = if let Some(colon_idx) = authority.rfind(':') {
        let host_part = &authority[..colon_idx];
        let port_part = &authority[colon_idx + 1..];
        let port = port_part
            .parse::<u16>()
            .map_err(|_| "URL port is invalid".to_string())?;
        if port == 0 || host_part.is_empty() {
            return Err("URL host or port is invalid".into());
        }
        (host_part.to_string(), port)
    } else {
        (authority.to_string(), 443)
    };

    Ok(ParsedHttpsUrl {
        host,
        port,
        path_and_query,
    })
}

enum HttpBytesResponse {
    Ok(Vec<u8>),
    Status(u32),
}

fn user_agent() -> String {
    format!("{REPO_NAME}/{CURRENT_VERSION}")
}

#[cfg(target_os = "windows")]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ============================================================================
// Windows native HTTPS client via WinHTTP (winhttp.dll, zero external crates)
// ============================================================================
#[cfg(target_os = "windows")]
mod winhttp {
    use super::*;
    use std::ffi::c_void;
    use std::io;

    type Hinternet = *mut c_void;
    type Bool = i32;
    type Dword = u32;
    type Word = u16;

    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: Dword = 0;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: Dword = 4;
    const WINHTTP_FLAG_SECURE: Dword = 0x0080_0000;
    const WINHTTP_QUERY_CONTENT_LENGTH: Dword = 5;
    const WINHTTP_QUERY_STATUS_CODE: Dword = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: Dword = 0x2000_0000;
    const WINHTTP_OPTION_REDIRECT_POLICY: Dword = 88;
    const WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP: Dword = 1;
    const WINHTTP_ADDREQ_FLAG_ADD: Dword = 0x2000_0000;
    const WINHTTP_ADDREQ_FLAG_REPLACE: Dword = 0x8000_0000;

    #[link(name = "winhttp")]
    unsafe extern "system" {
        fn WinHttpOpen(
            psz_agent_w: *const u16,
            dw_access_type: Dword,
            psz_proxy_w: *const u16,
            psz_proxy_bypass_w: *const u16,
            dw_flags: Dword,
        ) -> Hinternet;
        fn WinHttpCloseHandle(h_internet: Hinternet) -> Bool;
        fn WinHttpSetTimeouts(
            h_internet: Hinternet,
            n_resolve_timeout: i32,
            n_connect_timeout: i32,
            n_send_timeout: i32,
            n_receive_timeout: i32,
        ) -> Bool;
        fn WinHttpSetOption(
            h_internet: Hinternet,
            dw_option: Dword,
            lp_buffer: *const c_void,
            dw_buffer_length: Dword,
        ) -> Bool;
        fn WinHttpConnect(
            h_session: Hinternet,
            pswz_server_name: *const u16,
            n_server_port: Word,
            dw_reserved: Dword,
        ) -> Hinternet;
        fn WinHttpOpenRequest(
            h_connect: Hinternet,
            pwsz_verb: *const u16,
            pwsz_object_name: *const u16,
            pwsz_version: *const u16,
            pwsz_referrer: *const u16,
            ppwsz_accept_types: *const *const u16,
            dw_flags: Dword,
        ) -> Hinternet;
        fn WinHttpAddRequestHeaders(
            h_request: Hinternet,
            lpsz_headers: *const u16,
            dw_headers_length: Dword,
            dw_modifiers: Dword,
        ) -> Bool;
        fn WinHttpSendRequest(
            h_request: Hinternet,
            lpsz_headers: *const u16,
            dw_headers_length: Dword,
            lp_optional: *const c_void,
            dw_optional_length: Dword,
            dw_total_length: Dword,
            dw_context: usize,
        ) -> Bool;
        fn WinHttpReceiveResponse(h_request: Hinternet, lp_reserved: *mut c_void) -> Bool;
        fn WinHttpQueryHeaders(
            h_request: Hinternet,
            dw_info_level: Dword,
            pwsz_name: *const u16,
            lp_buffer: *mut c_void,
            lpdw_buffer_length: *mut Dword,
            lpdw_index: *mut Dword,
        ) -> Bool;
        fn WinHttpReadData(
            h_request: Hinternet,
            lp_buffer: *mut c_void,
            dw_number_of_bytes_to_read: Dword,
            lpdw_number_of_bytes_read: *mut Dword,
        ) -> Bool;
    }

    struct HandleGuard(Hinternet);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    struct OpenRequest {
        _session: HandleGuard,
        _connect: HandleGuard,
        request: HandleGuard,
        status_code: u32,
        content_length: Option<u64>,
    }

    fn open_get_request(
        url: &str,
        extra_headers: &[(&str, &str)],
        timeout_ms: u32,
    ) -> Result<OpenRequest, UpdateError> {
        let parsed = parse_https_url(url).map_err(UpdateError::Network)?;
        let ua = to_wide_null(&user_agent());

        let mut session_raw = unsafe {
            WinHttpOpen(
                ua.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        };
        if session_raw.is_null() {
            session_raw = unsafe {
                WinHttpOpen(
                    ua.as_ptr(),
                    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                )
            };
        }
        if session_raw.is_null() {
            return Err(UpdateError::Network(io::Error::last_os_error().to_string()));
        }
        let session = HandleGuard(session_raw);

        let t = timeout_ms.min(i32::MAX as u32) as i32;
        unsafe {
            WinHttpSetTimeouts(session.0, t, t, t, t);
        }

        let host_w = to_wide_null(&parsed.host);
        let connect_raw = unsafe { WinHttpConnect(session.0, host_w.as_ptr(), parsed.port, 0) };
        if connect_raw.is_null() {
            return Err(UpdateError::Network(io::Error::last_os_error().to_string()));
        }
        let connect = HandleGuard(connect_raw);

        let verb_w = to_wide_null("GET");
        let path_w = to_wide_null(&parsed.path_and_query);
        let request_raw = unsafe {
            WinHttpOpenRequest(
                connect.0,
                verb_w.as_ptr(),
                path_w.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        };
        if request_raw.is_null() {
            return Err(UpdateError::Network(io::Error::last_os_error().to_string()));
        }
        let request = HandleGuard(request_raw);

        let redirect_policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        unsafe {
            WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&redirect_policy as *const Dword).cast(),
                std::mem::size_of::<Dword>() as Dword,
            );
            WinHttpSetTimeouts(request.0, t, t, t, t);
        }

        for &(k, v) in extra_headers {
            let line = to_wide_null(&format!("{k}: {v}\r\n"));
            let ok = unsafe {
                WinHttpAddRequestHeaders(
                    request.0,
                    line.as_ptr(),
                    (line.len() - 1) as Dword,
                    WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
                )
            };
            if ok == 0 {
                return Err(UpdateError::Network(io::Error::last_os_error().to_string()));
            }
        }

        let sent = unsafe {
            WinHttpSendRequest(
                request.0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                0,
                0,
            )
        };
        if sent == 0 {
            return Err(UpdateError::Network(io::Error::last_os_error().to_string()));
        }

        let received = unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) };
        if received == 0 {
            return Err(UpdateError::Network(io::Error::last_os_error().to_string()));
        }

        let mut status_code: Dword = 0;
        let mut status_len = std::mem::size_of::<Dword>() as Dword;
        let ok = unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                (&mut status_code as *mut Dword).cast(),
                &mut status_len,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(UpdateError::Network(io::Error::last_os_error().to_string()));
        }

        let mut cl_buf = [0u16; 32];
        let mut cl_bytes = (cl_buf.len() * std::mem::size_of::<u16>()) as Dword;
        let cl_ok = unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_CONTENT_LENGTH,
                std::ptr::null(),
                cl_buf.as_mut_ptr().cast(),
                &mut cl_bytes,
                std::ptr::null_mut(),
            )
        };
        let content_length = if cl_ok != 0 {
            let len_u16 = (cl_bytes as usize) / std::mem::size_of::<u16>();
            let s = String::from_utf16_lossy(&cl_buf[..len_u16.min(cl_buf.len())]);
            s.trim().trim_end_matches('\0').parse::<u64>().ok()
        } else {
            None
        };

        Ok(OpenRequest {
            _session: session,
            _connect: connect,
            request,
            status_code,
            content_length,
        })
    }

    pub(super) fn get_bytes(
        url: &str,
        extra_headers: &[(&str, &str)],
        timeout_ms: u32,
        max_bytes: usize,
    ) -> Result<HttpBytesResponse, UpdateError> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        let req = open_get_request(url, extra_headers, timeout_ms)?;
        if req.status_code != 200 {
            return Ok(HttpBytesResponse::Status(req.status_code));
        }
        if let Some(cl) = req.content_length
            && cl > max_bytes as u64
        {
            return Err(UpdateError::Network("response size exceeds limit".into()));
        }

        let mut out = Vec::new();
        let mut chunk = [0u8; 16 * 1024];
        loop {
            if Instant::now() > deadline {
                return Err(UpdateError::Network("response timed out".into()));
            }
            let mut read: Dword = 0;
            let ok = unsafe {
                WinHttpReadData(
                    req.request.0,
                    chunk.as_mut_ptr().cast(),
                    chunk.len() as Dword,
                    &mut read,
                )
            };
            if ok == 0 {
                return Err(UpdateError::Network(io::Error::last_os_error().to_string()));
            }
            if read == 0 {
                break;
            }
            let next_len = out.len().saturating_add(read as usize);
            if next_len > max_bytes {
                return Err(UpdateError::Network("response size exceeds limit".into()));
            }
            out.extend_from_slice(&chunk[..read as usize]);
        }
        Ok(HttpBytesResponse::Ok(out))
    }
}

#[cfg(target_os = "windows")]
fn http_get_bytes(
    url: &str,
    extra_headers: &[(&str, &str)],
    timeout_ms: u32,
    max_bytes: usize,
) -> Result<HttpBytesResponse, UpdateError> {
    winhttp::get_bytes(url, extra_headers, timeout_ms, max_bytes)
}

#[cfg(not(target_os = "windows"))]
fn http_get_bytes(
    _url: &str,
    _extra_headers: &[(&str, &str)],
    _timeout_ms: u32,
    _max_bytes: usize,
) -> Result<HttpBytesResponse, UpdateError> {
    Err(UpdateError::Network(
        "WinHTTP client is only supported on Windows".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_pageforge_repository_and_official_url() {
        assert_eq!(REPO_OWNER, "dekunocode");
        assert_eq!(REPO_NAME, "PageForge");
        assert_eq!(FALLBACK_URL, "https://inakabito.net/apps/pageforge/");
        assert_eq!(CHECK_TIMEOUT_MS, 3_000);
        assert_eq!(CHECK_INTERVAL_SECS, 86_400);
        assert_eq!(
            latest_release_api_url(),
            "https://api.github.com/repos/dekunocode/PageForge/releases/latest"
        );
    }

    #[test]
    fn semver_parsing_and_comparison_cover_core_and_prerelease() {
        assert_eq!(
            SemVer::parse("v4.2.0").unwrap(),
            SemVer {
                major: 4,
                minor: 2,
                patch: 0,
                pre: None,
            }
        );
        assert_eq!(
            SemVer::parse("V4.3.1+build.42").unwrap().to_string(),
            "4.3.1"
        );
        assert!(SemVer::parse("4.2").is_none());
        assert!(SemVer::parse("4.2.0.1").is_none());
        assert!(SemVer::parse("v4.2.x").is_none());
        assert!(SemVer::parse("v4.2.0-").is_none());

        let is_newer = |cur: &str, cand: &str| {
            matches!((SemVer::parse(cur), SemVer::parse(cand)), (Some(a), Some(b)) if b > a)
        };
        assert!(is_newer("4.2.0", "v4.2.1"));
        assert!(is_newer("4.2.0", "4.3.0"));
        assert!(is_newer("4.2.9", "4.10.0"));
        assert!(is_newer("4.9.9", "5.0.0"));
        assert!(!is_newer("4.2.0", "v4.2.0"));
        assert!(!is_newer("4.2.1", "v4.2.0"));
        assert!(!is_newer("5.0.0", "4.9.9"));

        assert!(SemVer::parse("4.3.0").unwrap() > SemVer::parse("4.3.0-rc.1").unwrap());
        assert!(SemVer::parse("4.3.0-rc.10").unwrap() > SemVer::parse("4.3.0-rc.2").unwrap());
        assert!(SemVer::parse("4.3.0-beta.1").unwrap() > SemVer::parse("4.3.0-alpha.9").unwrap());
    }

    #[test]
    fn cooldown_enforces_24h_interval_and_auto_flag() {
        let base = 1_700_000_000u64;
        assert!(!should_auto_check(false, 0, base));
        assert!(!should_auto_check(false, base - CHECK_INTERVAL_SECS, base));

        assert!(should_auto_check(true, 0, base));

        assert!(!should_auto_check(true, base, base));
        assert!(!should_auto_check(true, base, base + CHECK_INTERVAL_SECS - 1));
        assert!(should_auto_check(true, base, base + CHECK_INTERVAL_SECS));
        assert!(should_auto_check(
            true,
            base,
            base + CHECK_INTERVAL_SECS + 3600
        ));

        assert!(!should_auto_check(true, base + 1000, base));
    }

    #[test]
    fn parse_release_response_excludes_draft_prerelease_and_older() {
        let valid_json = r###"{
            "tag_name": "v4.3.0",
            "draft": false,
            "prerelease": false,
            "body": "## What's New\n- Update checker"
        }"###;
        let outcome = parse_release_response(valid_json, "4.2.0").unwrap();
        let CheckOutcome::UpdateAvailable(info) = outcome else {
            panic!("expected UpdateAvailable");
        };
        assert_eq!(info.version, "4.3.0");
        assert!(info.release_notes.contains("Update checker"));

        // Same version -> UpToDate
        assert_eq!(
            parse_release_response(valid_json, "4.3.0").unwrap(),
            CheckOutcome::UpToDate
        );

        // Older release -> UpToDate
        assert_eq!(
            parse_release_response(valid_json, "4.4.0").unwrap(),
            CheckOutcome::UpToDate
        );

        // Prerelease flag -> excluded
        let pre_json = valid_json.replace("\"prerelease\": false", "\"prerelease\": true");
        assert_eq!(
            parse_release_response(&pre_json, "4.2.0").unwrap(),
            CheckOutcome::UpToDate
        );

        // Draft flag -> excluded
        let draft_json = valid_json.replace("\"draft\": false", "\"draft\": true");
        assert_eq!(
            parse_release_response(&draft_json, "4.2.0").unwrap(),
            CheckOutcome::UpToDate
        );

        // SemVer prerelease tag -> excluded
        let pre_tag_json = valid_json.replace("\"v4.3.0\"", "\"v4.3.0-rc.1\"");
        assert_eq!(
            parse_release_response(&pre_tag_json, "4.2.0").unwrap(),
            CheckOutcome::UpToDate
        );

        // Invalid JSON -> Parse error
        assert!(matches!(
            parse_release_response("{not json", "4.2.0"),
            Err(UpdateError::Parse(_))
        ));
    }

    #[test]
    fn parse_https_url_validates_scheme_host_and_port() {
        let p =
            parse_https_url("https://api.github.com/repos/dekunocode/PageForge/releases/latest")
                .unwrap();
        assert_eq!(p.host, "api.github.com");
        assert_eq!(p.port, 443);
        assert_eq!(
            p.path_and_query,
            "/repos/dekunocode/PageForge/releases/latest"
        );

        let p2 = parse_https_url("https://example.com:8443/dl?a=1#frag").unwrap();
        assert_eq!(p2.host, "example.com");
        assert_eq!(p2.port, 8443);
        assert_eq!(p2.path_and_query, "/dl?a=1");

        assert!(parse_https_url("http://insecure.example.com/a").is_err());
        assert!(parse_https_url("https://user@host/a").is_err());
        assert!(parse_https_url("https://host:0/a").is_err());
        assert!(open_url_in_browser("javascript:alert(1)").is_err());
    }
}
