use std::path::{Path, PathBuf};

const PROFILE_NAME: &str = "Serial Terminal";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegrationTarget {
    WindowsTerminal,
    VsCode,
}

fn current_exe_path() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取程序路径: {e}"))?;
    let s = exe.to_string_lossy().to_string();
    Ok(s.strip_prefix(r"\\?\").unwrap_or(&s).to_string())
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn vscode_profiles_key() -> &'static str {
    if cfg!(windows) {
        "terminal.integrated.profiles.windows"
    } else if cfg!(target_os = "macos") {
        "terminal.integrated.profiles.osx"
    } else {
        "terminal.integrated.profiles.linux"
    }
}

fn windows_terminal_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let base = PathBuf::from(local_app_data);
        paths.push(
            base.join("Packages")
                .join("Microsoft.WindowsTerminal_8wekyb3d8bbwe")
                .join("LocalState")
                .join("settings.json"),
        );
        paths.push(
            base.join("Packages")
                .join("Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe")
                .join("LocalState")
                .join("settings.json"),
        );
        paths.push(
            base.join("Microsoft")
                .join("Windows Terminal")
                .join("settings.json"),
        );
    }
    paths
}

fn vscode_settings_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    #[cfg(windows)]
    if let Ok(appdata) = std::env::var("APPDATA") {
        let base = PathBuf::from(appdata);
        paths.push(base.join("Code").join("User").join("settings.json"));
        let insiders = base.join("Code - Insiders").join("User").join("settings.json");
        if insiders.parent().is_some_and(Path::exists) {
            paths.push(insiders);
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        let base = PathBuf::from(home).join("Library").join("Application Support");
        paths.push(base.join("Code").join("User").join("settings.json"));
        let insiders = base.join("Code - Insiders").join("User").join("settings.json");
        if insiders.parent().is_some_and(Path::exists) {
            paths.push(insiders);
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let cfg_home = std::env::var("XDG_CONFIG_HOME")
            .ok()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var("HOME").ok().map(|h| PathBuf::from(h).join(".config")));
        if let Some(base) = cfg_home {
            paths.push(base.join("Code").join("User").join("settings.json"));
            let insiders = base.join("Code - Insiders").join("User").join("settings.json");
            if insiders.parent().is_some_and(Path::exists) {
                paths.push(insiders);
            }
        }
    }
    paths
}

/// Advance `i` past whitespace and JSONC comments (`//...` and `/*...*/`).
fn skip_ws_and_comments(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else {
            break;
        }
    }
    i
}

/// Given `start` at `"`, return `(unescaped_content, index_after_closing_quote)`.
fn parse_json_string(src: &str, start: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut i = start + 1;
    let mut out = String::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            return Some((out, i + 1));
        }
        if b == b'\\' && i + 1 < bytes.len() {
            let esc = bytes[i + 1];
            match esc {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                _ => {
                    out.push('\\');
                    out.push(esc as char);
                }
            }
            i += 2;
        } else {
            let ch = src[i..].chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

/// Given `start` at `{` or `[`, return the byte index of the matching `}` or `]`.
fn find_matching_delim(src: &str, start: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    let (open, close) = match bytes.get(start).copied()? {
        b'{' => (b'{', b'}'),
        b'[' => (b'[', b']'),
        _ => return None,
    };
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        i = skip_ws_and_comments(bytes, i);
        if i >= bytes.len() {
            break;
        }
        match bytes[i] {
            b'"' => {
                let (_, next) = parse_json_string(src, i)?;
                i = next;
            }
            c if c == open => {
                depth += 1;
                i += 1;
            }
            c if c == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

/// Find the byte range `(value_start, value_end)` of a key's value inside a JSON object `obj_start..=obj_end`.
/// Also returns `(key_start, value_end)` if needed for removal.
fn find_object_key_range(src: &str, obj_start: usize, obj_end: usize, key: &str) -> Option<(usize, usize, usize)> {
    let bytes = src.as_bytes();
    let mut i = skip_ws_and_comments(bytes, obj_start + 1);
    while i < obj_end {
        if bytes[i] == b',' {
            i = skip_ws_and_comments(bytes, i + 1);
            continue;
        }
        if bytes[i] != b'"' {
            return None;
        }
        let key_start = i;
        let (k, after_key) = parse_json_string(src, i)?;
        let mut j = skip_ws_and_comments(bytes, after_key);
        if bytes.get(j) != Some(&b':') {
            return None;
        }
        j = skip_ws_and_comments(bytes, j + 1);
        let val_start = j;
        let val_end = match bytes.get(j).copied()? {
            b'{' | b'[' => find_matching_delim(src, j)? + 1,
            b'"' => parse_json_string(src, j)?.1,
            _ => {
                let mut e = j;
                while e < obj_end && !matches!(bytes[e], b',' | b'}' | b']' | b'\r' | b'\n') {
                    e += 1;
                }
                src[j..e].trim_end().len() + j
            }
        };
        if k == key {
            return Some((key_start, val_start, val_end));
        }
        i = skip_ws_and_comments(bytes, val_end);
    }
    None
}

fn find_prev_non_ws_comment(src: &str, limit: usize, start: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    let mut i = limit;
    // Simple backward scan ignoring whitespace (comments before closing delim are rare, handled gracefully)
    while i > start {
        i -= 1;
        if !bytes[i].is_ascii_whitespace() {
            return Some(i);
        }
    }
    None
}

/// Insert a key-value entry before `obj_end` (`}`) of a JSON object.
fn insert_into_object(src: &str, obj_start: usize, obj_end: usize, entry_text: &str) -> String {
    let prev = find_prev_non_ws_comment(src, obj_end, obj_start + 1);
    let mut out = String::with_capacity(src.len() + entry_text.len() + 16);
    match prev {
        None => {
            out.push_str(&src[..obj_start + 1]);
            out.push('\n');
            out.push_str(entry_text);
            out.push('\n');
            out.push_str(&src[obj_end..]);
        }
        Some(p) => {
            let needs_comma = src.as_bytes()[p] != b',';
            out.push_str(&src[..p + 1]);
            if needs_comma {
                out.push(',');
            }
            out.push('\n');
            out.push_str(entry_text);
            out.push('\n');
            out.push_str(&src[obj_end..]);
        }
    }
    out
}

/// Remove a span `[span_start..span_end]` (either an object entry or array element) along with its comma.
fn remove_comma_item(src: &str, container_start: usize, container_end: usize, span_start: usize, span_end: usize) -> String {
    let bytes = src.as_bytes();
    let after = skip_ws_and_comments(bytes, span_end);
    let (cut_start, cut_end) = if after < container_end && bytes[after] == b',' {
        // Remove trailing comma and whitespace up to next line
        let mut end = after + 1;
        if bytes.get(end) == Some(&b'\r') {
            end += 1;
        }
        if bytes.get(end) == Some(&b'\n') {
            end += 1;
        }
        // Also trim leading spaces on the removed line
        let mut start = span_start;
        while start > container_start + 1 && matches!(bytes[start - 1], b' ' | b'\t') {
            start -= 1;
        }
        (start, end)
    } else if let Some(prev) = find_prev_non_ws_comment(src, span_start, container_start + 1)
        && bytes[prev] == b','
    {
        (prev, span_end)
    } else {
        (span_start, span_end)
    };
    let mut out = String::with_capacity(src.len());
    out.push_str(&src[..cut_start]);
    out.push_str(&src[cut_end..]);
    out
}

pub fn apply_windows_terminal_json(src: &str, exe_path: &str, install: bool) -> Result<(String, bool), String> {
    let bytes = src.as_bytes();
    let root_start = skip_ws_and_comments(bytes, 0);
    if bytes.get(root_start) != Some(&b'{') {
        return Err("Windows Terminal settings.json 格式无效".to_string());
    }
    let root_end = find_matching_delim(src, root_start)
        .ok_or_else(|| "Windows Terminal settings.json 括号不匹配".to_string())?;
    let (_, prof_val_start, prof_val_end) = find_object_key_range(src, root_start, root_end, "profiles")
        .ok_or_else(|| "未找到 profiles 字段".to_string())?;
    if bytes.get(prof_val_start) != Some(&b'{') {
        return Err("profiles 字段不是对象".to_string());
    }
    let (_, list_start, list_end_excl) =
        find_object_key_range(src, prof_val_start, prof_val_end - 1, "list")
            .ok_or_else(|| "未找到 profiles.list 数组".to_string())?;
    if bytes.get(list_start) != Some(&b'[') {
        return Err("profiles.list 不是数组".to_string());
    }
    let list_end = list_end_excl - 1;

    // Scan elements inside profiles.list
    let mut existing: Option<(usize, usize)> = None;
    let mut i = skip_ws_and_comments(bytes, list_start + 1);
    while i < list_end {
        if bytes[i] == b',' {
            i = skip_ws_and_comments(bytes, i + 1);
            continue;
        }
        if bytes[i] == b'{' {
            let elem_end = find_matching_delim(src, i).ok_or("数组元素括号不匹配")? + 1;
            if let Some((_, name_val_start, _)) = find_object_key_range(src, i, elem_end - 1, "name")
                && let Some((name, _)) = parse_json_string(src, name_val_start)
                && name == PROFILE_NAME
            {
                existing = Some((i, elem_end));
                break;
            }
            i = skip_ws_and_comments(bytes, elem_end);
        } else {
            break;
        }
    }

    let entry = format!(
        "      {{\n        \"name\": \"{PROFILE_NAME}\",\n        \"commandline\": \"{}\",\n        \"startingDirectory\": \"%USERPROFILE%\\\\Desktop\"\n      }}",
        escape_json_str(exe_path)
    );

    if install {
        if let Some((s, e)) = existing {
            let mut out = String::with_capacity(src.len() + 64);
            out.push_str(&src[..s]);
            out.push_str(entry.trim_start());
            out.push_str(&src[e..]);
            Ok((out, true))
        } else {
            Ok((insert_into_object(src, list_start, list_end, &entry), true))
        }
    } else if let Some((s, e)) = existing {
        Ok((remove_comma_item(src, list_start, list_end, s, e), true))
    } else {
        Ok((src.to_string(), false))
    }
}

pub fn apply_vscode_json(src: &str, exe_path: &str, install: bool) -> Result<(String, bool), String> {
    let trimmed = src.trim();
    let base = if trimmed.is_empty() { "{\n}" } else { src };
    let bytes = base.as_bytes();
    let root_start = skip_ws_and_comments(bytes, 0);
    if bytes.get(root_start) != Some(&b'{') {
        return Err("VS Code settings.json 格式无效".to_string());
    }
    let root_end = find_matching_delim(base, root_start)
        .ok_or_else(|| "VS Code settings.json 括号不匹配".to_string())?;
    let profiles_key = vscode_profiles_key();
    let esc_exe = escape_json_str(exe_path);
    let profile_entry = format!(
        "    \"{PROFILE_NAME}\": {{\n      \"path\": \"{esc_exe}\"\n    }}"
    );

    if let Some((_, prof_start, prof_end_excl)) =
        find_object_key_range(base, root_start, root_end, profiles_key)
    {
        if bytes.get(prof_start) != Some(&b'{') {
            return Err(format!("{profiles_key} 不是对象"));
        }
        let prof_end = prof_end_excl - 1;
        if let Some((k_start, _, v_end)) =
            find_object_key_range(base, prof_start, prof_end, PROFILE_NAME)
        {
            if install {
                let mut out = String::with_capacity(base.len() + 64);
                out.push_str(&base[..k_start]);
                out.push_str(profile_entry.trim_start());
                out.push_str(&base[v_end..]);
                Ok((out, true))
            } else {
                Ok((remove_comma_item(base, prof_start, prof_end, k_start, v_end), true))
            }
        } else if install {
            Ok((insert_into_object(base, prof_start, prof_end, &profile_entry), true))
        } else {
            Ok((base.to_string(), false))
        }
    } else if install {
        let full_block = format!(
            "  \"{profiles_key}\": {{\n{profile_entry}\n  }}"
        );
        Ok((insert_into_object(base, root_start, root_end, &full_block), true))
    } else {
        Ok((base.to_string(), false))
    }
}

fn paths_equal(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

pub fn has_wt_profile_with_path(src: &str, exe_path: &str) -> bool {
    let bytes = src.as_bytes();
    let root_start = skip_ws_and_comments(bytes, 0);
    if bytes.get(root_start) != Some(&b'{') {
        return false;
    }
    let Some(root_end) = find_matching_delim(src, root_start) else {
        return false;
    };
    let Some((_, prof_val_start, prof_val_end)) =
        find_object_key_range(src, root_start, root_end, "profiles")
    else {
        return false;
    };
    if bytes.get(prof_val_start) != Some(&b'{') {
        return false;
    }
    let Some((_, list_start, list_end_excl)) =
        find_object_key_range(src, prof_val_start, prof_val_end - 1, "list")
    else {
        return false;
    };
    if bytes.get(list_start) != Some(&b'[') {
        return false;
    }
    let list_end = list_end_excl - 1;
    let mut i = skip_ws_and_comments(bytes, list_start + 1);
    while i < list_end {
        if bytes[i] == b',' {
            i = skip_ws_and_comments(bytes, i + 1);
            continue;
        }
        if bytes[i] != b'{' {
            break;
        }
        let Some(elem_end_idx) = find_matching_delim(src, i) else {
            break;
        };
        let elem_end = elem_end_idx + 1;
        if let Some((_, name_val_start, _)) = find_object_key_range(src, i, elem_end_idx, "name")
            && let Some((name, _)) = parse_json_string(src, name_val_start)
            && name == PROFILE_NAME
            && let Some((_, cmd_val_start, _)) =
                find_object_key_range(src, i, elem_end_idx, "commandline")
            && let Some((cmd, _)) = parse_json_string(src, cmd_val_start)
        {
            return paths_equal(&cmd, exe_path);
        }
        i = skip_ws_and_comments(bytes, elem_end);
    }
    false
}

pub fn has_vscode_profile_with_path(src: &str, exe_path: &str) -> bool {
    let bytes = src.as_bytes();
    let root_start = skip_ws_and_comments(bytes, 0);
    if bytes.get(root_start) != Some(&b'{') {
        return false;
    }
    let Some(root_end) = find_matching_delim(src, root_start) else {
        return false;
    };
    let Some((_, prof_start, prof_end_excl)) =
        find_object_key_range(src, root_start, root_end, vscode_profiles_key())
    else {
        return false;
    };
    if bytes.get(prof_start) != Some(&b'{') {
        return false;
    }
    let Some((_, _, v_end)) =
        find_object_key_range(src, prof_start, prof_end_excl - 1, PROFILE_NAME)
    else {
        return false;
    };
    let Some((_, val_start, _)) =
        find_object_key_range(src, prof_start, prof_end_excl - 1, PROFILE_NAME)
    else {
        return false;
    };
    if bytes.get(val_start) != Some(&b'{') {
        return false;
    }
    if let Some((_, path_val_start, _)) = find_object_key_range(src, val_start, v_end - 1, "path")
        && let Some((p, _)) = parse_json_string(src, path_val_start)
    {
        return paths_equal(&p, exe_path);
    }
    false
}

pub fn is_integrated(target: IntegrationTarget) -> bool {
    let Ok(exe_path) = current_exe_path() else {
        return false;
    };
    match target {
        IntegrationTarget::WindowsTerminal => {
            if !cfg!(windows) {
                return false;
            }
            windows_terminal_paths().into_iter().any(|p| {
                p.exists()
                    && std::fs::read_to_string(&p)
                        .ok()
                        .is_some_and(|raw| has_wt_profile_with_path(&raw, &exe_path))
            })
        }
        IntegrationTarget::VsCode => vscode_settings_paths().into_iter().any(|p| {
            p.exists()
                && std::fs::read_to_string(&p)
                    .ok()
                    .is_some_and(|raw| has_vscode_profile_with_path(&raw, &exe_path))
        }),
    }
}

pub fn integrate(target: IntegrationTarget, install: bool) -> Result<String, String> {
    let exe_path = current_exe_path()?;
    match target {
        IntegrationTarget::WindowsTerminal => {
            if !cfg!(windows) {
                return Err("Windows Terminal 仅支持 Windows 系统".to_string());
            }
            let candidates: Vec<PathBuf> = windows_terminal_paths()
                .into_iter()
                .filter(|p| p.exists())
                .collect();
            if candidates.is_empty() {
                return Err("未找到 Windows Terminal 的 settings.json".to_string());
            }
            let mut updated = 0usize;
            for path in &candidates {
                let raw = std::fs::read_to_string(path)
                    .map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
                let (next, changed) = apply_windows_terminal_json(&raw, &exe_path, install)?;
                if changed {
                    std::fs::write(path, next)
                        .map_err(|e| format!("写入 {} 失败: {e}", path.display()))?;
                    updated += 1;
                }
            }
            if install {
                Ok("已集成到 Windows Terminal".to_string())
            } else if updated > 0 {
                Ok("已从 Windows Terminal 移除".to_string())
            } else {
                Ok("Windows Terminal 中未发现集成项".to_string())
            }
        }
        IntegrationTarget::VsCode => {
            let all_paths = vscode_settings_paths();
            let mut candidates: Vec<PathBuf> = all_paths
                .iter()
                .filter(|p| p.exists() || (install && p.parent().is_some_and(Path::exists)))
                .cloned()
                .collect();
            if candidates.is_empty() && install && let Some(first) = all_paths.into_iter().next() {
                if let Some(parent) = first.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("创建目录失败: {e}"))?;
                }
                candidates.push(first);
            }
            if candidates.is_empty() {
                return Err("未找到 VS Code 的 settings.json".to_string());
            }
            let mut updated = 0usize;
            for path in &candidates {
                let raw = if path.exists() {
                    std::fs::read_to_string(path)
                        .map_err(|e| format!("读取 {} 失败: {e}", path.display()))?
                } else {
                    "{}\n".to_string()
                };
                let (next, changed) = apply_vscode_json(&raw, &exe_path, install)?;
                if changed {
                    std::fs::write(path, next)
                        .map_err(|e| format!("写入 {} 失败: {e}", path.display()))?;
                    updated += 1;
                }
            }
            if install {
                Ok("已集成到 VS Code".to_string())
            } else if updated > 0 {
                Ok("已从 VS Code 移除".to_string())
            } else {
                Ok("VS Code 中未发现集成项".to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_windows_terminal_add_update_remove() {
        let sample = r#"{
  // comment
  "profiles": {
    "list": [
      { "name": "PowerShell" },
    ]
  }
}"#;
        let (added, ch1) = apply_windows_terminal_json(sample, r"C:\bin\serial.exe", true).unwrap();
        assert!(ch1);
        assert!(added.contains(r"C:\\bin\\serial.exe"));
        assert!(added.contains("Serial Terminal"));
        assert!(has_wt_profile_with_path(&added, r"C:\bin\serial.exe"));
        assert!(!has_wt_profile_with_path(&added, r"D:\other\serial.exe"));

        let (updated, ch2) = apply_windows_terminal_json(&added, r"D:\new\serial.exe", true).unwrap();
        assert!(ch2);
        assert!(updated.contains(r"D:\\new\\serial.exe"));
        assert!(!updated.contains(r"C:\\bin\\serial.exe"));

        let (removed, ch3) = apply_windows_terminal_json(&updated, r"D:\new\serial.exe", false).unwrap();
        assert!(ch3);
        assert!(!removed.contains("Serial Terminal"));
        assert!(removed.contains("PowerShell"));
    }

    #[test]
    fn test_vscode_add_update_remove() {
        let sample = r#"{
  "editor.fontSize": 14
}"#;
        let (added, ch1) = apply_vscode_json(sample, r"C:\bin\serial.exe", true).unwrap();
        assert!(ch1);
        assert!(added.contains(vscode_profiles_key()));
        assert!(added.contains("Serial Terminal"));
        assert!(has_vscode_profile_with_path(&added, r"C:\bin\serial.exe"));
        assert!(!has_vscode_profile_with_path(&added, r"D:\other\serial.exe"));

        let (updated, ch2) = apply_vscode_json(&added, r"D:\app\serial.exe", true).unwrap();
        assert!(ch2);
        assert!(updated.contains(r"D:\\app\\serial.exe"));
        assert!(!updated.contains(r"C:\\bin\\serial.exe"));

        let (removed, ch3) = apply_vscode_json(&updated, r"D:\app\serial.exe", false).unwrap();
        assert!(ch3);
        assert!(!removed.contains("Serial Terminal"));
        assert!(removed.contains("editor.fontSize"));
    }
}
