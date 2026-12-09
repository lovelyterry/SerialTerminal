use std::path::{Path, PathBuf};
use std::process::Command;

const REPO: &str = "lovelyterry/SerialTerminal";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate(String),
    Available { version: String, url: String },
    Downloading(String),
    Updated(String),
    Error(String),
}

#[derive(Debug)]
pub enum UpdateEvent {
    Checked(Result<UpdateCheck, String>),
    Downloaded(Result<String, String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheck {
    UpToDate(String),
    Available { version: String, url: String },
}

pub fn platform_asset_name() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("serial-terminal-windows-x86_64.exe"),
        ("windows", "aarch64") => Some("serial-terminal-windows-arm64.exe"),
        ("linux", "x86_64") => Some("serial-terminal-linux-x86_64"),
        ("linux", "aarch64") => Some("serial-terminal-linux-arm64"),
        ("macos", "x86_64") => Some("serial-terminal-macos-x86_64"),
        ("macos", "aarch64") => Some("serial-terminal-macos-arm64"),
        _ => None,
    }
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

fn extract_json_string_after(haystack: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = haystack.find(&needle)?;
    let rest = &haystack[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after_colon = rest[colon + 1..].trim_start();
    if !after_colon.starts_with('"') {
        return None;
    }
    let bytes = after_colon.as_bytes();
    let mut i = 1;
    let mut out = String::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            return Some(out);
        }
        if b == b'\\' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                other => {
                    out.push('\\');
                    out.push(other as char);
                }
            }
            i += 2;
        } else {
            let ch = after_colon[i..].chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

pub fn parse_release_json(json: &str, asset_name: &str) -> Result<UpdateCheck, String> {
    let tag = extract_json_string_after(json, "tag_name")
        .ok_or_else(|| "无法解析最新版本号".to_string())?;
    let current = env!("CARGO_PKG_VERSION");
    if !is_newer_version(current, &tag) {
        return Ok(UpdateCheck::UpToDate(format!("v{current}")));
    }
    let expected_suffix = format!("/{asset_name}");
    let url = json
        .match_indices("\"browser_download_url\"")
        .find_map(|(idx, _)| {
            let candidate = extract_json_string_after(&json[idx..], "browser_download_url")?;
            if candidate.ends_with(&expected_suffix) {
                Some(candidate)
            } else {
                None
            }
        })
        .unwrap_or_else(|| {
            format!("https://github.com/{REPO}/releases/download/{tag}/{asset_name}")
        });
    Ok(UpdateCheck::Available { version: tag, url })
}

pub fn check_latest_release() -> Result<UpdateCheck, String> {
    let asset = platform_asset_name().ok_or_else(|| "当前平台暂不支持自动更新".to_string())?;
    let api_url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "8",
            "--max-time",
            "15",
            "-H",
            "Accept: application/vnd.github+json",
            "-A",
            "SerialTerminal",
            &api_url,
        ])
        .output()
        .map_err(|e| format!("无法调用 curl 检查更新: {e}"))?;
    if !out.status.success() {
        return Err("检查更新失败，请检查网络".to_string());
    }
    let body = String::from_utf8_lossy(&out.stdout);
    parse_release_json(&body, asset)
}

fn current_exe_clean() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
    let s = exe.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        Ok(PathBuf::from(stripped))
    } else {
        Ok(exe)
    }
}

pub fn cleanup_old_binary() {
    if let Ok(exe) = current_exe_clean() {
        let old = old_backup_path(&exe);
        if old.exists() {
            let _ = std::fs::remove_file(old);
        }
    }
}

fn old_backup_path(exe: &Path) -> PathBuf {
    let mut os = exe.as_os_str().to_os_string();
    os.push(".old");
    PathBuf::from(os)
}

pub fn download_and_replace(url: &str, version: &str) -> Result<String, String> {
    let exe = current_exe_clean()?;
    let mut tmp_os = exe.as_os_str().to_os_string();
    tmp_os.push(".new");
    let tmp_path = PathBuf::from(tmp_os);

    let status = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "10",
            "--max-time",
            "120",
            "-A",
            "SerialTerminal",
            "-o",
        ])
        .arg(&tmp_path)
        .arg(url)
        .status()
        .map_err(|e| format!("无法启动 curl 下载: {e}"))?;

    if !status.success() {
        let _ = std::fs::remove_file(&tmp_path);
        return Err("下载更新失败".to_string());
    }

    let meta = std::fs::metadata(&tmp_path).map_err(|e| format!("读取下载文件失败: {e}"))?;
    if meta.len() < 100 * 1024 {
        let _ = std::fs::remove_file(&tmp_path);
        return Err("下载文件不完整".to_string());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&tmp_path, perms)
            .map_err(|e| format!("设置执行权限失败: {e}"))?;
    }

    let old_path = old_backup_path(&exe);
    if old_path.exists() {
        let _ = std::fs::remove_file(&old_path);
    }

    #[cfg(windows)]
    {
        std::fs::rename(&exe, &old_path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp_path);
            format!("替换旧程序失败: {e}")
        })?;
        if let Err(e) = std::fs::rename(&tmp_path, &exe) {
            let _ = std::fs::rename(&old_path, &exe);
            return Err(format!("写入新程序失败: {e}"));
        }
    }

    #[cfg(not(windows))]
    {
        std::fs::rename(&tmp_path, &exe).map_err(|e| {
            let _ = std::fs::remove_file(&tmp_path);
            format!("替换程序失败: {e}")
        })?;
    }

    Ok(version.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparison() {
        assert_eq!(parse_semver("v1.1.0"), Some((1, 1, 0)));
        assert_eq!(parse_semver("1.2.3"), Some((1, 2, 3)));
        assert!(is_newer_version("1.1.0", "v1.1.1"));
        assert!(is_newer_version("1.1.0", "v1.2.0"));
        assert!(!is_newer_version("1.1.0", "v1.1.0"));
        assert!(!is_newer_version("1.1.0", "v1.0.9"));
    }

    #[test]
    fn test_parse_release_json() {
        let sample = r#"{
  "tag_name": "v9.9.0",
  "assets": [
    {"browser_download_url": "https://github.com/lovelyterry/SerialTerminal/releases/download/v9.9.0/serial-terminal-linux-x86_64"},
    {"browser_download_url": "https://github.com/lovelyterry/SerialTerminal/releases/download/v9.9.0/serial-terminal-windows-x86_64.exe"}
  ]
}"#;
        let res = parse_release_json(sample, "serial-terminal-windows-x86_64.exe").unwrap();
        assert_eq!(
            res,
            UpdateCheck::Available {
                version: "v9.9.0".to_string(),
                url: "https://github.com/lovelyterry/SerialTerminal/releases/download/v9.9.0/serial-terminal-windows-x86_64.exe".to_string(),
            }
        );
    }
}
