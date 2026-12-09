#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;

use crate::charset::CharsetSpec;
use crate::config::{
    DataBitsOption, FlowControlOption, NewlineMode, ParityOption, SerialConfig, StopBitsOption,
};

/// Parse user-entered hex string like "AA 55 01,0d 0a" or "0xAA 0x55" into raw bytes.
pub fn parse_hex_input(input: &str) -> Result<Vec<u8>, String> {
    let mut cleaned = String::with_capacity(input.len());
    for token in input.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        if token.is_empty() {
            continue;
        }
        let hex = token
            .strip_prefix("0x")
            .or_else(|| token.strip_prefix("0X"))
            .unwrap_or(token);
        if hex.is_empty() || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("非法十六进制内容: '{token}'"));
        }
        if hex.len() == 1 {
            cleaned.push('0');
            cleaned.push_str(hex);
        } else {
            cleaned.push_str(hex);
        }
    }

    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    if !cleaned.len().is_multiple_of(2) {
        return Err("十六进制字节长度必须为偶数".to_string());
    }

    let mut out = Vec::with_capacity(cleaned.len() / 2);
    for pair in cleaned.as_bytes().as_chunks::<2>().0 {
        let s = std::str::from_utf8(pair).map_err(|_| "无效字符".to_string())?;
        let val = u8::from_str_radix(s, 16).map_err(|_| format!("无效字节: {s}"))?;
        out.push(val);
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumKind {
    None,
    ModbusCrc16,
    Sum8,
    Xor8,
}

impl ChecksumKind {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "crc16" | "modbus" => Self::ModbusCrc16,
            "sum8" | "sum" => Self::Sum8,
            "xor8" | "xor" => Self::Xor8,
            _ => Self::None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::ModbusCrc16 => "crc16",
            Self::Sum8 => "sum8",
            Self::Xor8 => "xor8",
        }
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "无校验",
            Self::ModbusCrc16 => "Modbus CRC16",
            Self::Sum8 => "累加和 (Sum8)",
            Self::Xor8 => "异或和 (Xor8)",
        }
    }

    pub fn cycle(self, delta: isize) -> Self {
        const ALL: &[ChecksumKind] = &[
            ChecksumKind::None,
            ChecksumKind::ModbusCrc16,
            ChecksumKind::Sum8,
            ChecksumKind::Xor8,
        ];
        let idx = ALL.iter().position(|&c| c == self).unwrap_or(0) as isize;
        ALL[((idx + delta).rem_euclid(ALL.len() as isize)) as usize]
    }

    pub fn append_to(self, buf: &mut Vec<u8>) {
        if buf.is_empty() {
            return;
        }
        match self {
            Self::None => {}
            Self::ModbusCrc16 => {
                let mut crc: u16 = 0xFFFF;
                for &b in buf.iter() {
                    crc ^= u16::from(b);
                    for _ in 0..8 {
                        if (crc & 1) != 0 {
                            crc = (crc >> 1) ^ 0xA001;
                        } else {
                            crc >>= 1;
                        }
                    }
                }
                buf.push((crc & 0xFF) as u8);
                buf.push((crc >> 8) as u8);
            }
            Self::Sum8 => {
                let sum = buf.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
                buf.push(sum);
            }
            Self::Xor8 => {
                let x = buf.iter().fold(0u8, |acc, &b| acc ^ b);
                buf.push(x);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetCommand {
    pub name: String,
    pub payload: String,
    pub is_hex: bool,
    pub append_newline: bool,
    pub checksum: ChecksumKind,
}

impl PresetCommand {
    pub fn build_bytes(
        &self,
        in_charset: &CharsetSpec,
        newline: NewlineMode,
    ) -> Result<Vec<u8>, String> {
        let mut bytes = if self.is_hex {
            parse_hex_input(&self.payload)?
        } else {
            in_charset.encode_str(&self.payload)
        };
        self.checksum.append_to(&mut bytes);
        if !self.is_hex && self.append_newline {
            bytes.extend_from_slice(newline.bytes());
        }
        Ok(bytes)
    }
}

#[derive(Debug, Clone)]
pub struct NamedProfile {
    pub name: String,
    pub config: SerialConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoReplyRule {
    pub name: String,
    pub trigger: String,
    pub reply: String,
    pub append_newline: bool,
    pub enabled: bool,
}

fn store_dir() -> PathBuf {
    #[cfg(windows)]
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata).join("SerialForWindowsTerminal");
    }
    #[cfg(not(windows))]
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config/SerialForWindowsTerminal");
    }
    PathBuf::from(".")
}

fn escape_field(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('#', "\\#")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn unescape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('#') => out.push('#'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn load_presets() -> Vec<PresetCommand> {
    let path = store_dir().join("presets.tsv");
    let Ok(content) = fs::read_to_string(&path) else {
        return default_presets();
    };
    let mut items = Vec::new();
    for line in content.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 5 {
            continue;
        }
        items.push(PresetCommand {
            name: unescape_field(cols[0]),
            payload: unescape_field(cols[1]),
            is_hex: cols[2] == "1",
            append_newline: cols[3] == "1",
            checksum: ChecksumKind::parse(cols[4]),
        });
    }
    items
}

fn write_file_atomic(path: &std::path::Path, content: &str) {
    let tmp = path.with_extension("tsv.tmp");
    if fs::write(&tmp, content).is_ok() {
        if fs::rename(&tmp, path).is_err() {
            let _ = fs::write(path, content);
            let _ = fs::remove_file(&tmp);
        }
    } else {
        let _ = fs::write(path, content);
    }
}

pub fn save_presets(items: &[PresetCommand]) {
    let dir = store_dir();
    let _ = fs::create_dir_all(&dir);
    let mut out = String::from("# name\tpayload\tis_hex\tappend_nl\tchecksum\n");
    for it in items {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            escape_field(&it.name),
            escape_field(&it.payload),
            if it.is_hex { 1 } else { 0 },
            if it.append_newline { 1 } else { 0 },
            it.checksum.as_str(),
        ));
    }
    write_file_atomic(&dir.join("presets.tsv"), &out);
}

fn default_presets() -> Vec<PresetCommand> {
    vec![
        PresetCommand {
            name: "AT 测试".into(),
            payload: "AT".into(),
            is_hex: false,
            append_newline: true,
            checksum: ChecksumKind::None,
        },
        PresetCommand {
            name: "查看版本".into(),
            payload: "AT+GMR".into(),
            is_hex: false,
            append_newline: true,
            checksum: ChecksumKind::None,
        },
        PresetCommand {
            name: "Modbus 读寄存器 (自动CRC)".into(),
            payload: "01 03 00 00 00 02".into(),
            is_hex: true,
            append_newline: false,
            checksum: ChecksumKind::ModbusCrc16,
        },
    ]
}

pub fn load_profiles() -> Vec<NamedProfile> {
    let path = store_dir().join("profiles.tsv");
    let Ok(content) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in content.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 11 {
            continue;
        }
        let mut cfg = SerialConfig {
            port_name: unescape_field(cols[1]),
            baud_rate: cols[2]
                .parse::<u32>()
                .ok()
                .filter(|&b| b > 0)
                .unwrap_or(115200),
            data_bits: DataBitsOption::from_u32(cols[3].parse::<u32>().unwrap_or(8)),
            stop_bits: StopBitsOption::from_reg(cols[4].parse::<u32>().unwrap_or(0)),
            parity: ParityOption::from_reg(cols[5].parse::<u32>().unwrap_or(0)),
            flow_control: FlowControlOption::from_reg(cols[6].parse::<u32>().unwrap_or(0)),
            in_charset: CharsetSpec::parse(&unescape_field(cols[7])).unwrap_or_default(),
            out_charset: CharsetSpec::parse(&unescape_field(cols[8])).unwrap_or_default(),
            newline: NewlineMode::from_reg(cols[9].parse::<u32>().unwrap_or(0)),
            echo_mode: cols[10] == "1",
            ..Default::default()
        };
        if let Some(ar) = cols.get(11) {
            cfg.auto_reconnect = *ar == "1";
        }
        out.push(NamedProfile {
            name: unescape_field(cols[0]),
            config: cfg,
        });
    }
    out
}

pub fn save_profiles(items: &[NamedProfile]) {
    let dir = store_dir();
    let _ = fs::create_dir_all(&dir);
    let mut out = String::from(
        "# name\tport\tbaud\tdata\tstop\tparity\tflow\tin_cs\tout_cs\tnl\techo\treconnect\n",
    );
    for p in items {
        let c = &p.config;
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            escape_field(&p.name),
            escape_field(&c.port_name),
            c.baud_rate,
            c.data_bits.to_u32(),
            c.stop_bits.to_reg(),
            c.parity.to_reg(),
            c.flow_control.to_reg(),
            escape_field(c.in_charset.label()),
            escape_field(c.out_charset.label()),
            c.newline.to_reg(),
            if c.echo_mode { 1 } else { 0 },
            if c.auto_reconnect { 1 } else { 0 },
        ));
    }
    write_file_atomic(&dir.join("profiles.tsv"), &out);
}

pub fn load_autoreplies() -> Vec<AutoReplyRule> {
    let path = store_dir().join("autoreply.tsv");
    let Ok(content) = fs::read_to_string(&path) else {
        return default_autoreplies();
    };
    let mut out = Vec::new();
    for line in content.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 5 {
            continue;
        }
        out.push(AutoReplyRule {
            name: unescape_field(cols[0]),
            trigger: unescape_field(cols[1]),
            reply: unescape_field(cols[2]),
            append_newline: cols[3] == "1",
            enabled: cols[4] == "1",
        });
    }
    out
}

pub fn save_autoreplies(items: &[AutoReplyRule]) {
    let dir = store_dir();
    let _ = fs::create_dir_all(&dir);
    let mut out = String::from("# name\ttrigger\treply\tappend_nl\tenabled\n");
    for r in items {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            escape_field(&r.name),
            escape_field(&r.trigger),
            escape_field(&r.reply),
            if r.append_newline { 1 } else { 0 },
            if r.enabled { 1 } else { 0 },
        ));
    }
    write_file_atomic(&dir.join("autoreply.tsv"), &out);
}

fn default_autoreplies() -> Vec<AutoReplyRule> {
    vec![AutoReplyRule {
        name: "中断 U-Boot 启动".into(),
        trigger: "Hit any key to stop autoboot".into(),
        reply: String::new(),
        append_newline: true,
        enabled: false,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_checksums() {
        let mut crc_frame = vec![0x01, 0x03, 0x00, 0x00, 0x00, 0x02];
        ChecksumKind::ModbusCrc16.append_to(&mut crc_frame);
        assert_eq!(crc_frame, vec![0x01, 0x03, 0x00, 0x00, 0x00, 0x02, 0xC4, 0x0B]);

        let mut sum_frame = vec![0xAA, 0x55, 0x01];
        ChecksumKind::Sum8.append_to(&mut sum_frame);
        assert_eq!(sum_frame, vec![0xAA, 0x55, 0x01, 0x00]);

        let mut xor_frame = vec![0x01, 0x02, 0x04];
        ChecksumKind::Xor8.append_to(&mut xor_frame);
        assert_eq!(xor_frame, vec![0x01, 0x02, 0x04, 0x07]);
    }
}
