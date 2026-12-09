#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serialport::{DataBits, FlowControl, Parity, StopBits};

use crate::charset::CharsetSpec;

pub const BAUD_PRESETS: &[u32] = &[
    110, 300, 600, 1200, 2400, 4800, 9600, 14400, 19200, 38400, 56000, 57600, 115200, 128000,
    230400, 256000, 460800, 921600, 1500000, 2000000,
];

pub const DEFAULT_TIME_FMT: &str = "[%H:%M:%S%.3f]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataBitsOption {
    Five,
    Six,
    Seven,
    Eight,
}

impl DataBitsOption {
    pub const ALL: &'static [Self] = &[Self::Five, Self::Six, Self::Seven, Self::Eight];

    pub fn from_u32(val: u32) -> Self {
        match val {
            5 => Self::Five,
            6 => Self::Six,
            7 => Self::Seven,
            _ => Self::Eight,
        }
    }

    pub fn to_u32(self) -> u32 {
        match self {
            Self::Five => 5,
            Self::Six => 6,
            Self::Seven => 7,
            Self::Eight => 8,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Five => "5",
            Self::Six => "6",
            Self::Seven => "7",
            Self::Eight => "8",
        }
    }

    pub fn to_serialport(self) -> DataBits {
        match self {
            Self::Five => DataBits::Five,
            Self::Six => DataBits::Six,
            Self::Seven => DataBits::Seven,
            Self::Eight => DataBits::Eight,
        }
    }

    pub fn cycle(self, delta: isize) -> Self {
        let idx = Self::ALL.iter().position(|&x| x == self).unwrap_or(3) as isize;
        let len = Self::ALL.len() as isize;
        Self::ALL[((idx + delta).rem_euclid(len)) as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopBitsOption {
    One,
    Two,
}

impl StopBitsOption {
    pub const ALL: &'static [Self] = &[Self::One, Self::Two];

    pub fn from_reg(val: u32) -> Self {
        match val {
            2 => Self::Two,
            _ => Self::One,
        }
    }

    pub fn to_reg(self) -> u32 {
        match self {
            Self::One => 0,
            Self::Two => 2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::One => "1",
            Self::Two => "2",
        }
    }

    pub fn to_serialport(self) -> StopBits {
        match self {
            Self::One => StopBits::One,
            Self::Two => StopBits::Two,
        }
    }

    pub fn cycle(self, delta: isize) -> Self {
        let idx = Self::ALL.iter().position(|&x| x == self).unwrap_or(0) as isize;
        let len = Self::ALL.len() as isize;
        Self::ALL[((idx + delta).rem_euclid(len)) as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParityOption {
    None,
    Odd,
    Even,
}

impl ParityOption {
    pub const ALL: &'static [Self] = &[Self::None, Self::Odd, Self::Even];

    pub fn from_reg(val: u32) -> Self {
        match val {
            1 => Self::Odd,
            2 => Self::Even,
            _ => Self::None,
        }
    }

    pub fn to_reg(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Odd => 1,
            Self::Even => 2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Odd => "ODD",
            Self::Even => "EVEN",
        }
    }

    pub fn short_char(self) -> char {
        match self {
            Self::None => 'N',
            Self::Odd => 'O',
            Self::Even => 'E',
        }
    }

    pub fn to_serialport(self) -> Parity {
        match self {
            Self::None => Parity::None,
            Self::Odd => Parity::Odd,
            Self::Even => Parity::Even,
        }
    }

    pub fn cycle(self, delta: isize) -> Self {
        let idx = Self::ALL.iter().position(|&x| x == self).unwrap_or(0) as isize;
        let len = Self::ALL.len() as isize;
        Self::ALL[((idx + delta).rem_euclid(len)) as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowControlOption {
    None,
    Software,
    Hardware,
}

impl FlowControlOption {
    pub const ALL: &'static [Self] = &[Self::None, Self::Software, Self::Hardware];

    pub fn from_reg(val: u32) -> Self {
        match val {
            1 => Self::Software,
            2 => Self::Hardware,
            _ => Self::None,
        }
    }

    pub fn to_reg(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Software => 1,
            Self::Hardware => 2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Software => "XON/XOFF",
            Self::Hardware => "RTS/CTS",
        }
    }

    pub fn to_serialport(self) -> FlowControl {
        match self {
            Self::None => FlowControl::None,
            Self::Software => FlowControl::Software,
            Self::Hardware => FlowControl::Hardware,
        }
    }

    pub fn cycle(self, delta: isize) -> Self {
        let idx = Self::ALL.iter().position(|&x| x == self).unwrap_or(0) as isize;
        let len = Self::ALL.len() as isize;
        Self::ALL[((idx + delta).rem_euclid(len)) as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewlineMode {
    Cr,
    CrLf,
    Lf,
}

impl NewlineMode {
    pub const ALL: &'static [Self] = &[Self::Cr, Self::CrLf, Self::Lf];

    pub fn from_reg(val: u32) -> Self {
        match val {
            1 => Self::CrLf,
            2 => Self::Lf,
            _ => Self::Cr,
        }
    }

    pub fn parse(val: &str) -> Result<Self, String> {
        match val.trim().to_ascii_lowercase().as_str() {
            "cr" | "\\r" | "\r" => Ok(Self::Cr),
            "crlf" | "\\r\\n" | "\r\n" => Ok(Self::CrLf),
            "lf" | "\\n" | "\n" => Ok(Self::Lf),
            _ => Err(format!("无效换行符 '{val}'，支持 cr / crlf / lf")),
        }
    }

    pub fn to_reg(self) -> u32 {
        match self {
            Self::Cr => 0,
            Self::CrLf => 1,
            Self::Lf => 2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Cr => "CR (\\r)",
            Self::CrLf => "CRLF (\\r\\n)",
            Self::Lf => "LF (\\n)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Cr => "CR",
            Self::CrLf => "CRLF",
            Self::Lf => "LF",
        }
    }

    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::Cr => b"\r",
            Self::CrLf => b"\r\n",
            Self::Lf => b"\n",
        }
    }

    pub fn cycle(self, delta: isize) -> Self {
        let idx = Self::ALL.iter().position(|&x| x == self).unwrap_or(0) as isize;
        let len = Self::ALL.len() as isize;
        Self::ALL[((idx + delta).rem_euclid(len)) as usize]
    }
}

#[derive(Debug, Clone)]
pub struct SerialConfig {
    pub port_name: String,
    pub baud_rate: u32,
    pub data_bits: DataBitsOption,
    pub stop_bits: StopBitsOption,
    pub parity: ParityOption,
    pub flow_control: FlowControlOption,
    /// Charset used when encoding user input sent to device
    pub in_charset: CharsetSpec,
    /// Charset used when decoding device output for terminal display
    pub out_charset: CharsetSpec,
    pub echo_mode: bool,
    pub newline: NewlineMode,
    pub auto_reconnect: bool,
    pub time_fmt: String,
}

impl Default for SerialConfig {
    fn default() -> Self {
        Self {
            port_name: String::new(),
            baud_rate: 115200,
            data_bits: DataBitsOption::Eight,
            stop_bits: StopBitsOption::One,
            parity: ParityOption::None,
            flow_control: FlowControlOption::None,
            in_charset: CharsetSpec::utf8(),
            out_charset: CharsetSpec::utf8(),
            echo_mode: false,
            newline: NewlineMode::Cr,
            auto_reconnect: true,
            time_fmt: DEFAULT_TIME_FMT.to_string(),
        }
    }
}

impl SerialConfig {
    pub fn summary(&self) -> String {
        format!(
            "{} {} {}{}{}",
            if self.port_name.is_empty() {
                "-"
            } else {
                &self.port_name
            },
            self.baud_rate,
            self.data_bits.label(),
            self.parity.short_char(),
            self.stop_bits.label(),
        )
    }

    pub fn charset_summary(&self) -> String {
        if self.in_charset == self.out_charset {
            self.out_charset.label().to_string()
        } else {
            format!("{}->{}", self.in_charset.label(), self.out_charset.label())
        }
    }

    pub fn com_number(&self) -> Option<u32> {
        let upper = self.port_name.trim().to_ascii_uppercase();
        upper.strip_prefix("COM").and_then(|n| n.parse::<u32>().ok())
    }

    #[cfg(windows)]
    pub fn load() -> Self {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;

        let mut cfg = Self::default();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(key) = hkcu.open_subkey("SOFTWARE\\SerialForWindowsTerminal") {
            if let Ok(serial_num) = key.get_value::<u32, _>("Serial")
                && serial_num > 0
            {
                cfg.port_name = format!("COM{serial_num}");
            }
            if let Ok(baud) = key.get_value::<u32, _>("BaudRate")
                && baud > 0
            {
                cfg.baud_rate = baud;
            }
            if let Ok(word_len) = key.get_value::<u32, _>("WordLength") {
                cfg.data_bits = DataBitsOption::from_u32(word_len);
            }
            if let Ok(stop_bit) = key.get_value::<u32, _>("StopBit") {
                cfg.stop_bits = StopBitsOption::from_reg(stop_bit);
            }
            if let Ok(parity) = key.get_value::<u32, _>("Parity") {
                cfg.parity = ParityOption::from_reg(parity);
            }
            if let Ok(flow) = key.get_value::<u32, _>("FlowControl") {
                cfg.flow_control = FlowControlOption::from_reg(flow);
            }
            if let Ok(enc) = key.get_value::<u32, _>("EncodingFormat") {
                let spec = if enc == 1 {
                    CharsetSpec::gbk()
                } else {
                    CharsetSpec::utf8()
                };
                cfg.in_charset = spec.clone();
                cfg.out_charset = spec;
            }
            if let Ok(in_cs) = key.get_value::<String, _>("InCharset")
                && let Ok(spec) = CharsetSpec::parse(&in_cs)
            {
                cfg.in_charset = spec;
            }
            if let Ok(out_cs) = key.get_value::<String, _>("OutCharset")
                && let Ok(spec) = CharsetSpec::parse(&out_cs)
            {
                cfg.out_charset = spec;
            }
            if let Ok(echo) = key.get_value::<u32, _>("EchoMode") {
                cfg.echo_mode = echo != 0;
            }
            if let Ok(nl) = key.get_value::<u32, _>("NewlineMode") {
                cfg.newline = NewlineMode::from_reg(nl);
            }
            if let Ok(ar) = key.get_value::<u32, _>("AutoReconnect") {
                cfg.auto_reconnect = ar != 0;
            }
            if let Ok(tf) = key.get_value::<String, _>("TimeFmt")
                && !tf.trim().is_empty()
            {
                cfg.time_fmt = tf;
            }
        }
        cfg
    }

    #[cfg(not(windows))]
    pub fn load() -> Self {
        Self::default()
    }

    #[cfg(windows)]
    pub fn save(&self) {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok((key, _)) = hkcu.create_subkey("SOFTWARE\\SerialForWindowsTerminal") {
            let serial_num = self.com_number().unwrap_or(0);
            let _ = key.set_value("Serial", &serial_num);
            let _ = key.set_value("BaudRate", &self.baud_rate);
            let _ = key.set_value("WordLength", &self.data_bits.to_u32());
            let _ = key.set_value("StopBit", &self.stop_bits.to_reg());
            let _ = key.set_value("Parity", &self.parity.to_reg());
            let _ = key.set_value("FlowControl", &self.flow_control.to_reg());
            let legacy_enc: u32 = if self.out_charset.is_gbk() { 1 } else { 0 };
            let _ = key.set_value("EncodingFormat", &legacy_enc);
            let _ = key.set_value("InCharset", &self.in_charset.label());
            let _ = key.set_value("OutCharset", &self.out_charset.label());
            let echo: u32 = if self.echo_mode { 1 } else { 0 };
            let _ = key.set_value("EchoMode", &echo);
            let _ = key.set_value("NewlineMode", &self.newline.to_reg());
            let ar: u32 = if self.auto_reconnect { 1 } else { 0 };
            let _ = key.set_value("AutoReconnect", &ar);
            let _ = key.set_value("TimeFmt", &self.time_fmt);
        }
    }

    #[cfg(not(windows))]
    pub fn save(&self) {}
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedConfig {
    pub is_network: bool,
    pub port_name: String,
    pub baud_rate: u32,
    pub data_bits: u32,
    pub parity: u32,
    pub stop_bits: u32,
    pub flow_control: u32,
    pub charset: String,
    pub in_charset: String,
    pub time_fmt: String,
    pub newline: u32,
    pub echo_mode: bool,
    pub net_protocol: String,
    pub net_host: String,
    pub net_port: u16,
    pub net_local_port: u16,
    pub net_udp_broadcast: bool,
    pub net_multicast_addr: String,
    pub net_idle_timeout_secs: u64,
    pub net_ssh_user: String,
    pub net_ssh_password: String,
    pub net_ssh_key_path: String,
    pub timestamp: bool,
    pub auto_reconnect: bool,
    pub show_input_box: bool,
    pub repeat_send: bool,
    pub repeat_interval_ms: u64,
    pub scrollback_lines: usize,
    pub input_box_height: u16,
    pub language: String,
}

impl Default for PersistedConfig {
    fn default() -> Self {
        let serial = SerialConfig::default();
        Self {
            is_network: false,
            port_name: serial.port_name,
            baud_rate: serial.baud_rate,
            data_bits: serial.data_bits.to_u32(),
            parity: serial.parity.to_reg(),
            stop_bits: serial.stop_bits.to_reg(),
            flow_control: serial.flow_control.to_reg(),
            charset: serial.out_charset.label().to_string(),
            in_charset: serial.in_charset.label().to_string(),
            time_fmt: serial.time_fmt,
            newline: serial.newline.to_reg(),
            echo_mode: serial.echo_mode,
            net_protocol: "tcp_client".to_string(),
            net_host: "127.0.0.1".to_string(),
            net_port: 8080,
            net_local_port: 0,
            net_udp_broadcast: false,
            net_multicast_addr: String::new(),
            net_idle_timeout_secs: 0,
            net_ssh_user: "root".to_string(),
            net_ssh_password: String::new(),
            net_ssh_key_path: String::new(),
            timestamp: false,
            auto_reconnect: true,
            show_input_box: false,
            repeat_send: false,
            repeat_interval_ms: 1000,
            scrollback_lines: 10_000,
            input_box_height: 2,
            language: "auto".to_string(),
        }
    }
}

pub fn config_file_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("serial-terminal").join("config.toml"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|p| p.join("Library").join("Application Support").join("serial-terminal").join("config.toml"))
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
            && !xdg.is_empty()
        {
            return Some(PathBuf::from(xdg).join("serial-terminal").join("config.toml"));
        }
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|p| p.join(".config").join("serial-terminal").join("config.toml"))
    }
}

impl PersistedConfig {
    pub fn load() -> Self {
        if let Some(path) = config_file_path()
            && let Ok(text) = fs::read_to_string(&path)
        {
            match toml::from_str::<Self>(&text) {
                Ok(cfg) => return cfg,
                Err(e) => {
                    let bak = path.with_extension("toml.bak");
                    let _ = fs::copy(&path, &bak);
                    eprintln!("Warning: 配置文件解析失败 ({e})，已备份至 {}", bak.display());
                }
            }
        }
        // Fallback to legacy Windows registry settings on first run if present
        let serial = SerialConfig::load();
        Self {
            port_name: serial.port_name,
            baud_rate: serial.baud_rate,
            data_bits: serial.data_bits.to_u32(),
            parity: serial.parity.to_reg(),
            stop_bits: serial.stop_bits.to_reg(),
            flow_control: serial.flow_control.to_reg(),
            charset: serial.out_charset.label().to_string(),
            in_charset: serial.in_charset.label().to_string(),
            time_fmt: serial.time_fmt,
            newline: serial.newline.to_reg(),
            echo_mode: serial.echo_mode,
            auto_reconnect: serial.auto_reconnect,
            ..Self::default()
        }
    }

    pub fn save(&self) {
        let Some(path) = config_file_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(text) = toml::to_string_pretty(self) {
            let tmp = path.with_extension("toml.tmp");
            if fs::write(&tmp, &text).is_ok() {
                if fs::rename(&tmp, &path).is_err() {
                    let _ = fs::write(&path, &text);
                    let _ = fs::remove_file(&tmp);
                }
            } else {
                let _ = fs::write(&path, &text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_com_number_parsing() {
        let mut cfg = SerialConfig {
            port_name: "com12".into(),
            ..Default::default()
        };
        assert_eq!(cfg.com_number(), Some(12));
        cfg.port_name = "COM3".into();
        assert_eq!(cfg.com_number(), Some(3));
        cfg.port_name = "/dev/ttyUSB0".into();
        assert_eq!(cfg.com_number(), None);
    }

    #[test]
    fn test_persisted_config_toml_roundtrip() {
        let cfg = PersistedConfig {
            port_name: "COM9".into(),
            baud_rate: 921600,
            scrollback_lines: 0,
            auto_reconnect: false,
            ..Default::default()
        };
        let toml_str = toml::to_string_pretty(&cfg).unwrap();
        let parsed: PersistedConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed.port_name, "COM9");
        assert_eq!(parsed.baud_rate, 921600);
        assert_eq!(parsed.scrollback_lines, 0);
        assert!(!parsed.auto_reconnect);
    }
}
