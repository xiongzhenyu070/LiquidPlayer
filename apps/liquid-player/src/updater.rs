//! Multi-source update checker using native Windows WinHTTP (system proxy aware,
//! zero extra crates) with Mainland-China-friendly CDN fallbacks:
//! 1. Optional custom HTTPS manifest URL (`LIQUID_UPDATE_URL` or `config.custom_update_url`)
//! 2. jsDelivr Cloudflare Anycast CDN (`testingcf.jsdelivr.net/.../version.json`)
//! 3. jsDelivr primary CDN (`cdn.jsdelivr.net/.../version.json`)
//! 4. GitHub Releases API (`api.github.com/repos/.../releases/latest`)
//! 5. jsDelivr package metadata API (`data.jsdelivr.com/v1/package/gh/...`)

use crate::UserEvent;
use std::thread;
use winit::event_loop::EventLoopProxy;

const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const DEFAULT_RELEASE_URL: &str = "https://github.com/xiongzhenyu070/LiquidPlayer/releases/latest";
const MAX_BODY_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub download_url: String,
    pub notes: String,
    pub source_label: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate {
        current: String,
        source: &'static str,
    },
    Available(ReleaseInfo),
    Failed(String),
}

#[derive(Debug, Clone, Copy)]
enum EndpointKind {
    Manifest,
    GithubRelease,
    JsdelivrMeta,
}

struct Endpoint {
    url: String,
    kind: EndpointKind,
    label: &'static str,
}

/// Parses `v1.2.3` or `1.2.3-beta.1` into `((major, minor, patch), is_prerelease)`.
fn parse_semver(raw: &str) -> Option<((u64, u64, u64), bool, &str)> {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    if s.is_empty() {
        return None;
    }
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, p),
        None => (s, ""),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(((major, minor, patch), !pre.is_empty(), pre))
}

pub fn is_newer_version(current: &str, remote: &str) -> bool {
    let (Some((c_num, c_pre, c_pre_s)), Some((r_num, r_pre, r_pre_s))) =
        (parse_semver(current), parse_semver(remote))
    else {
        return false;
    };
    if r_num != c_num {
        return r_num > c_num;
    }
    match (c_pre, r_pre) {
        (true, false) => true,
        (false, true) => false,
        (true, true) => r_pre_s > c_pre_s,
        (false, false) => false,
    }
}

pub fn is_safe_https_url(url: &str) -> bool {
    url.starts_with("https://")
        && url.len() > 10
        && url.len() <= 512
        && !url.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '\'')
}

fn clean_version_string(raw: &str) -> String {
    raw.trim().trim_start_matches(['v', 'V']).to_string()
}

fn parse_manifest(body: &str, source_label: &'static str, is_en: bool) -> Result<ReleaseInfo, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| format!("invalid json: {e}"))?;
    let ver_raw = v
        .get("version")
        .and_then(|x| x.as_str())
        .ok_or_else(|| "missing version field".to_string())?;
    let version = clean_version_string(ver_raw);
    if parse_semver(&version).is_none() {
        return Err(format!("invalid version: {ver_raw}"));
    }
    let url = v
        .get("url")
        .and_then(|x| x.as_str())
        .filter(|u| is_safe_https_url(u))
        .unwrap_or(DEFAULT_RELEASE_URL)
        .to_string();
    let notes = if is_en {
        v.get("notes_en")
            .or_else(|| v.get("notes_zh"))
            .and_then(|x| x.as_str())
    } else {
        v.get("notes_zh")
            .or_else(|| v.get("notes_en"))
            .and_then(|x| x.as_str())
    }
    .unwrap_or("")
    .trim()
    .to_string();
    Ok(ReleaseInfo {
        version,
        download_url: url,
        notes,
        source_label,
    })
}

fn parse_github_release(body: &str, source_label: &'static str) -> Result<ReleaseInfo, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| format!("invalid json: {e}"))?;
    let tag = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .ok_or_else(|| "missing tag_name".to_string())?;
    let version = clean_version_string(tag);
    if parse_semver(&version).is_none() {
        return Err(format!("invalid tag_name: {tag}"));
    }
    let url = v
        .get("html_url")
        .and_then(|x| x.as_str())
        .filter(|u| is_safe_https_url(u))
        .unwrap_or(DEFAULT_RELEASE_URL)
        .to_string();
    let notes = v
        .get("body")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .unwrap_or("")
        .to_string();
    Ok(ReleaseInfo {
        version,
        download_url: url,
        notes,
        source_label,
    })
}

fn parse_jsdelivr_meta(body: &str, source_label: &'static str) -> Result<ReleaseInfo, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| format!("invalid json: {e}"))?;
    let latest_tag = v
        .get("tags")
        .and_then(|t| t.get("latest"))
        .and_then(|x| x.as_str())
        .map(clean_version_string)
        .filter(|s| parse_semver(s).is_some());

    let chosen = latest_tag.or_else(|| {
        v.get("versions")
            .and_then(|arr| arr.as_array())
            .and_then(|arr| {
                let mut best: Option<String> = None;
                for item in arr {
                    let s = match item.as_str() {
                        Some(raw) => clean_version_string(raw),
                        None => continue,
                    };
                    if let Some((_, is_pre, _)) = parse_semver(&s) {
                        if is_pre {
                            continue;
                        }
                        if best
                            .as_deref()
                            .map(|b| is_newer_version(b, &s))
                            .unwrap_or(true)
                        {
                            best = Some(s);
                        }
                    }
                }
                best
            })
    });

    let version = chosen.ok_or_else(|| "no valid version in jsdelivr metadata".to_string())?;
    let url = format!("https://github.com/xiongzhenyu070/LiquidPlayer/releases/tag/v{version}");
    Ok(ReleaseInfo {
        version,
        download_url: url,
        notes: String::new(),
        source_label,
    })
}

fn parse_https_url(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "only https:// URLs are supported".to_string())?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if host_port.is_empty() {
        return Err("empty host".to_string());
    }
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => {
            let parsed = p.parse::<u16>().map_err(|_| "invalid port".to_string())?;
            (h, parsed)
        }
        None => (host_port, 443),
    };
    Ok((host.to_string(), port, path.to_string()))
}

#[cfg(target_os = "windows")]
fn https_get_json(url: &str) -> Result<String, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };

    struct WinHttpGuard(*mut core::ffi::c_void);
    impl Drop for WinHttpGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    let (host, port, path) = parse_https_url(url)?;
    let to_wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let ua = to_wide(&format!("LiquidPlayer/{CURRENT_VERSION}"));
    let host_w = to_wide(&host);
    let verb_w = to_wide("GET");
    let path_w = to_wide(&path);
    let headers_w: Vec<u16> = "Accept: application/json\r\n"
        .encode_utf16()
        .collect();

    unsafe {
        let session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }
        let _session_g = WinHttpGuard(session);
        let _ = WinHttpSetTimeouts(session, 3500, 3500, 4000, 4500);

        let connect = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), port, 0);
        if connect.is_null() {
            return Err("WinHttpConnect failed".to_string());
        }
        let _connect_g = WinHttpGuard(connect);

        let request = WinHttpOpenRequest(
            connect,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            core::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            return Err("WinHttpOpenRequest failed".to_string());
        }
        let _request_g = WinHttpGuard(request);

        WinHttpSendRequest(request, Some(&headers_w), None, 0, 0, 0)
            .map_err(|e| format!("send failed: {e}"))?;
        WinHttpReceiveResponse(request, core::ptr::null_mut())
            .map_err(|e| format!("receive failed: {e}"))?;

        let mut status_code: u32 = 0;
        let mut status_len: u32 = size_of::<u32>() as u32;
        let mut idx: u32 = 0;
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status_code as *mut u32).cast()),
            &mut status_len,
            &mut idx,
        )
        .map_err(|e| format!("status query failed: {e}"))?;

        if status_code != 200 {
            return Err(format!("HTTP {status_code}"));
        }

        let mut body = Vec::with_capacity(1024);
        loop {
            let mut avail: u32 = 0;
            WinHttpQueryDataAvailable(request, &mut avail)
                .map_err(|e| format!("query avail failed: {e}"))?;
            if avail == 0 {
                break;
            }
            let remaining = MAX_BODY_BYTES.saturating_sub(body.len());
            if remaining == 0 {
                break;
            }
            let to_read = (avail as usize).min(remaining).min(8192);
            let mut chunk = vec![0u8; to_read];
            let mut read_bytes: u32 = 0;
            WinHttpReadData(
                request,
                chunk.as_mut_ptr().cast(),
                to_read as u32,
                &mut read_bytes,
            )
            .map_err(|e| format!("read failed: {e}"))?;
            if read_bytes == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read_bytes as usize]);
        }

        String::from_utf8(body).map_err(|e| format!("invalid utf8: {e}"))
    }
}

#[cfg(not(target_os = "windows"))]
fn https_get_json(_url: &str) -> Result<String, String> {
    Err("HTTP client only enabled on Windows".to_string())
}

fn build_endpoints(custom_url: &str) -> Vec<Endpoint> {
    let mut eps = Vec::with_capacity(5);
    if let Ok(env_url) = std::env::var("LIQUID_UPDATE_URL") {
        let trimmed = env_url.trim();
        if is_safe_https_url(trimmed) {
            eps.push(Endpoint {
                url: trimmed.to_string(),
                kind: EndpointKind::Manifest,
                label: "Custom",
            });
        }
    } else if is_safe_https_url(custom_url.trim()) {
        eps.push(Endpoint {
            url: custom_url.trim().to_string(),
            kind: EndpointKind::Manifest,
            label: "Custom",
        });
    }
    eps.push(Endpoint {
        url: "https://testingcf.jsdelivr.net/gh/xiongzhenyu070/LiquidPlayer@main/version.json"
            .to_string(),
        kind: EndpointKind::Manifest,
        label: "jsDelivr CF",
    });
    eps.push(Endpoint {
        url: "https://cdn.jsdelivr.net/gh/xiongzhenyu070/LiquidPlayer@main/version.json"
            .to_string(),
        kind: EndpointKind::Manifest,
        label: "jsDelivr CDN",
    });
    eps.push(Endpoint {
        url: "https://api.github.com/repos/xiongzhenyu070/LiquidPlayer/releases/latest"
            .to_string(),
        kind: EndpointKind::GithubRelease,
        label: "GitHub API",
    });
    eps.push(Endpoint {
        url: "https://data.jsdelivr.com/v1/package/gh/xiongzhenyu070/LiquidPlayer".to_string(),
        kind: EndpointKind::JsdelivrMeta,
        label: "jsDelivr Tags",
    });
    eps
}

pub fn spawn_update_check(custom_url: String, silent: bool, proxy: EventLoopProxy<UserEvent>) {
    let is_en = crate::i18n::is_en();
    let _ = thread::Builder::new()
        .name("liquid-updater".to_string())
        .spawn(move || {
            let eps = build_endpoints(&custom_url);
            let mut last_err = String::new();
            let mut result: Option<UpdateStatus> = None;

            for ep in eps {
                match https_get_json(&ep.url) {
                    Ok(body) => {
                        let parsed = match ep.kind {
                            EndpointKind::Manifest => parse_manifest(&body, ep.label, is_en),
                            EndpointKind::GithubRelease => parse_github_release(&body, ep.label),
                            EndpointKind::JsdelivrMeta => parse_jsdelivr_meta(&body, ep.label),
                        };
                        match parsed {
                            Ok(info) => {
                                if is_newer_version(CURRENT_VERSION, &info.version) {
                                    result = Some(UpdateStatus::Available(info));
                                } else {
                                    result = Some(UpdateStatus::UpToDate {
                                        current: CURRENT_VERSION.to_string(),
                                        source: ep.label,
                                    });
                                }
                                break;
                            }
                            Err(e) => {
                                log::debug!("Update source {} parse failed: {e}", ep.label);
                                last_err = format!("{}: {e}", ep.label);
                            }
                        }
                    }
                    Err(e) => {
                        log::debug!("Update source {} request failed: {e}", ep.label);
                        last_err = format!("{}: {e}", ep.label);
                    }
                }
            }

            let status = result.unwrap_or_else(|| {
                if last_err.is_empty() {
                    UpdateStatus::Failed("All update sources unreachable".to_string())
                } else {
                    UpdateStatus::Failed(last_err)
                }
            });
            log::info!("Update check finished (silent={silent}): {status:?}");
            let _ = proxy.send_event(UserEvent::UpdateChecked { status, silent });
        });
}

pub fn open_https_url(url: &str) {
    if !is_safe_https_url(url) {
        log::warn!("Refused to open unsafe URL: {url}");
        return;
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer.exe").arg(url).spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_prefixes_and_prerelease() {
        assert!(is_newer_version("1.0.0", "1.0.1"));
        assert!(is_newer_version("1.0.0", "v1.1.0"));
        assert!(is_newer_version("1.0.0", "2.0.0"));
        assert!(!is_newer_version("1.0.0", "1.0.0"));
        assert!(!is_newer_version("1.2.0", "1.1.9"));
        assert!(is_newer_version("1.0.0-beta.1", "1.0.0"));
        assert!(!is_newer_version("1.0.0", "1.0.0-rc.1"));
        assert!(is_newer_version("1.0.0-alpha.1", "1.0.0-beta.1"));
        assert!(!is_newer_version("1.0.0", "invalid"));
    }

    #[test]
    fn parses_manifest_github_and_jsdelivr_schemas() {
        let m = r#"{"version":"1.2.0","url":"https://github.com/xiongzhenyu070/LiquidPlayer/releases/tag/v1.2.0","notes_zh":"新特性","notes_en":"New feature"}"#;
        let info_zh = parse_manifest(m, "jsDelivr CF", false).unwrap();
        assert_eq!(info_zh.version, "1.2.0");
        assert_eq!(info_zh.notes, "新特性");
        let info_en = parse_manifest(m, "jsDelivr CF", true).unwrap();
        assert_eq!(info_en.notes, "New feature");

        let gh = r###"{"tag_name":"v1.3.1","html_url":"https://github.com/xiongzhenyu070/LiquidPlayer/releases/tag/v1.3.1","body":"## Release\nBug fixes and speedups\nMore details"}"###;
        let info_gh = parse_github_release(gh, "GitHub API").unwrap();
        assert_eq!(info_gh.version, "1.3.1");
        assert_eq!(info_gh.notes, "Bug fixes and speedups");

        let jsd = r#"{"tags":{"latest":"1.4.0"},"versions":["1.4.0","1.3.0","1.0.0"]}"#;
        let info_jsd = parse_jsdelivr_meta(jsd, "jsDelivr Tags").unwrap();
        assert_eq!(info_jsd.version, "1.4.0");
        assert_eq!(
            info_jsd.download_url,
            "https://github.com/xiongzhenyu070/LiquidPlayer/releases/tag/v1.4.0"
        );

        let jsd_fallback = r#"{"tags":{},"versions":["2.0.0-beta.1","1.2.3","1.1.0"]}"#;
        let info_fb = parse_jsdelivr_meta(jsd_fallback, "jsDelivr Tags").unwrap();
        assert_eq!(info_fb.version, "1.2.3");
    }

    #[test]
    fn url_validation_rejects_non_https_and_injection() {
        assert!(is_safe_https_url("https://example.com/version.json"));
        assert!(!is_safe_https_url("http://example.com/version.json"));
        assert!(!is_safe_https_url("https://example.com/a\"b"));
        assert!(!is_safe_https_url("https://example.com/a b"));
        assert!(!is_safe_https_url("javascript:alert(1)"));
    }
}
