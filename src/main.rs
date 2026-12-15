mod charset;
mod config;
mod dialog;
mod forward;
mod i18n;
mod integration;
mod network;
mod presets;
mod serial;
mod ssh;
mod telnet;
mod ui;
mod updater;
mod websocket;
mod xyzmodem;

use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::num::NonZeroU16;
use std::sync::{OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use arboard::Clipboard;
use chrono::Local;
use crossterm::cursor::{Hide, MoveTo, SetCursorStyle, Show};
use crossterm::event::{
    self, DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
    KeyboardEnhancementFlags, MouseButton, MouseEvent, MouseEventKind, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use crossterm::style::{
    Attribute, Color as CtColor, Print, ResetColor, SetAttribute, SetBackgroundColor,
    SetForegroundColor,
};
use crossterm::terminal::{
    BeginSynchronizedUpdate, Clear, ClearType, EndSynchronizedUpdate, EnterAlternateScreen,
    LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use crossterm::{execute, queue};
use encoding_rs::Decoder;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color as RtColor, Modifier};
use regex::Regex;

use crate::charset::{CHARSET_PRESETS, CharsetSpec};
use crate::i18n::{Lang, LanguageMode, Tr};
use crate::config::{
    BAUD_PRESETS, DataBitsOption, FlowControlOption, NewlineMode, ParityOption, PersistedConfig,
    SerialConfig, StopBitsOption,
};
use crate::network::{NetConfig, NetEvent, NetProtocol, NetworkConnection};
use crate::serial::{PinState, PortEntry, SerialConnection, SerialEvent, list_ports};
use crate::ui::{
    DropdownState, FilterLine, HitMap, PreInputAction, PressedButton, ScrollbarTarget, SearchMatch,
    SettingItem, SettingsTab,
};
use crate::xyzmodem::{
    XyModemSession, XyOutcome, XyProtocol, ZmodemOutcome, ZmodemSession, find_zmodem_init,
    parse_dropped_file,
};

fn inline_input_allows(item: SettingItem, candidate: &str) -> bool {
    static RE_DIGITS: OnceLock<Regex> = OnceLock::new();
    static RE_HOST_CHARS: OnceLock<Regex> = OnceLock::new();
    static RE_IPV4_CHARS: OnceLock<Regex> = OnceLock::new();

    match item {
        SettingItem::BaudRate
        | SettingItem::NetPort
        | SettingItem::NetLocalPort
        | SettingItem::RepeatSend
        | SettingItem::ScrollbackLines => {
            RE_DIGITS.get_or_init(|| Regex::new(r"^\d*$").expect("valid regex")).is_match(candidate)
        }
        SettingItem::NetHost => RE_HOST_CHARS
            .get_or_init(|| Regex::new(r"^[A-Za-z0-9._:\-\[\]/?=&]*$").expect("valid regex"))
            .is_match(candidate),
        SettingItem::NetMulticast => RE_IPV4_CHARS
            .get_or_init(|| Regex::new(r"^[0-9.]*$").expect("valid regex"))
            .is_match(candidate),
        _ => true,
    }
}

enum PendingDialog {
    SaveLog,
    SendZmodem,
    RecvZmodem,
    SendXy(XyProtocol),
    RecvXy(XyProtocol),
    SshKey,
}

enum Transport {
    Serial(SerialConnection),
    Network(NetworkConnection),
}

impl Transport {
    fn send(&self, data: Vec<u8>) -> Result<(), String> {
        match self {
            Self::Serial(conn) => conn.send(data),
            Self::Network(conn) => conn.send(data),
        }
    }
}

struct OutputFormatter {
    timestamp: bool,
    time_fmt: String,
    decoder: Decoder,
    at_line_start: bool,
}

impl OutputFormatter {
    fn new(timestamp: bool, time_fmt: String, decoder: Decoder) -> Self {
        Self {
            timestamp,
            time_fmt,
            decoder,
            at_line_start: true,
        }
    }

    fn set_out_charset(&mut self, decoder: Decoder) {
        self.decoder = decoder;
    }

    fn format_bytes(&mut self, bytes: &[u8]) -> String {
        self.format_text(bytes)
    }

    fn format_text(&mut self, bytes: &[u8]) -> String {
        let mut decoded = String::with_capacity(bytes.len() * 2);
        let mut offset = 0;
        while offset < bytes.len() {
            let (_res, read, _had_errors) =
                self.decoder.decode_to_string(&bytes[offset..], &mut decoded, false);
            offset += read;
            if read == 0 {
                break;
            }
        }

        if !self.timestamp {
            return decoded;
        }

        let mut out = String::with_capacity(decoded.len() + 32);
        for ch in decoded.chars() {
            if self.at_line_start && ch != '\r' && ch != '\n' {
                let ts = Local::now().format(&self.time_fmt).to_string();
                out.push_str(&ts);
                out.push(' ');
                self.at_line_start = false;
            }
            out.push(ch);
            if ch == '\n' {
                self.at_line_start = true;
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TermSelMode {
    Char,
    Word,
    Line,
}

pub struct AppState {
    pub is_network: bool,
    pub serial_cfg: SerialConfig,
    pub net_cfg: NetConfig,
    transport: Option<Transport>,
    connecting: Option<mpsc::Receiver<Result<(Transport, String), String>>>,
    pub pins: PinState,
    pub net_clients: usize,
    pub timestamp: bool,
    pub auto_reconnect: bool,
    pub repeat_send: bool,
    pub repeat_interval_ms: u64,
    pub scrollback_lines: usize,
    next_repeat_at: Option<Instant>,
    pub log_file: Option<BufWriter<File>>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub show_transfer_rate: bool,
    pub rx_rate_bps: u64,
    pub tx_rate_bps: u64,
    last_rate_rx: u64,
    last_rate_tx: u64,
    last_rate_tick: Instant,
    next_reconnect_at: Option<Instant>,
    pub last_notice: String,
    pub in_settings: bool,
    pub show_input_box: bool,
    pub wt_integrated: bool,
    pub vscode_integrated: bool,
    pub update_status: updater::UpdateStatus,
    update_rx: Option<mpsc::Receiver<updater::UpdateEvent>>,
    pub panel_collapsed: bool,
    pub input_box_height: u16,
    pub focus_input_in_split: bool,
    pub focus_terminal: bool,
    resizing_input_box: bool,
    pub dragging_scrollbar: Option<ScrollbarTarget>,
    pressed_btn: Option<PressedButton>,
    press_origin_btn: Option<PressedButton>,
    button_flash: Option<(PressedButton, Instant)>,
    mouse_resize_cursor: bool,
    pub input_scroll: usize,
    pub input_follow_bottom: bool,
    pre_input_history: Vec<String>,
    pre_history_idx: Option<usize>,
    pub active_tab: SettingsTab,
    pub selected_item: SettingItem,
    last_toggle_click: Option<(SettingItem, Instant)>,
    pub settings_scroll: usize,
    pub dropdown: Option<DropdownState>,
    pub editing_item: Option<SettingItem>,
    pub edit_buf: String,
    pub edit_cursor: usize,
    pub should_quit: bool,
    pub language_mode: LanguageMode,
    pub spinner_idx: usize,
    last_spinner_tick: Instant,
    pub title_dirty: bool,
    pub term_parser: vt100::Parser,
    pub term_max_sb: usize,
    pub term_sel: Option<((u16, isize), (u16, isize))>,
    term_sel_anchor: Option<(u16, isize)>,
    term_sel_anchor_span: Option<((u16, isize), (u16, isize))>,
    term_sel_mode: TermSelMode,
    term_sel_drag_pos: Option<(u16, u16)>,
    selecting_terminal: bool,
    selecting_input: bool,
    last_click_info: Option<(u16, u16, Instant, u8)>,
    last_input_char_at: Option<Instant>,
    paste_burst_pending_search: bool,
    pub pre_input_buf: String,
    pub pre_input_cursor: usize,
    pub pre_input_sel_anchor: Option<usize>,
    pre_input_kill_buf: String,
    pub search_open: bool,
    pub search_regex: bool,
    pub search_case_sensitive: bool,
    pub search_filter: bool,
    pub search_regex_err: bool,
    pub search_matches: Vec<SearchMatch>,
    pub filter_lines: Vec<FilterLine>,
    pub filter_scroll: usize,
    pub search_idx: Option<usize>,
    pub search_max_sb: usize,
    search_dirty: bool,
    last_search_at: Instant,
    pub zmodem: Option<ZmodemSession>,
    pub xymodem: Option<XyModemSession>,
    pending_dialog: Option<(PendingDialog, mpsc::Receiver<Option<std::path::PathBuf>>)>,
    rx_zmodem_tail: Vec<u8>,
    pub cached_ports: Vec<PortEntry>,
    last_port_scan: Instant,
    last_log_flush: Instant,
    formatter: OutputFormatter,
}

impl AppState {
    fn new(tw: u16, th: u16) -> Self {
        let p = PersistedConfig::load();
        let cached_ports = list_ports();
        let def = SerialConfig::default();
        let out_charset = CharsetSpec::parse(&p.charset).unwrap_or_else(|_| def.out_charset.clone());
        let in_charset = if p.in_charset.is_empty() {
            out_charset.clone()
        } else {
            CharsetSpec::parse(&p.in_charset).unwrap_or_else(|_| out_charset.clone())
        };
        let port_name = if p.port_name.is_empty()
            && let Some(first) = cached_ports.first()
        {
            first.port_name.clone()
        } else {
            p.port_name
        };
        let serial_cfg = SerialConfig {
            port_name,
            baud_rate: p.baud_rate.max(1),
            data_bits: DataBitsOption::from_u32(p.data_bits),
            parity: ParityOption::from_reg(p.parity),
            stop_bits: StopBitsOption::from_reg(p.stop_bits),
            flow_control: FlowControlOption::from_reg(p.flow_control),
            in_charset,
            out_charset,
            newline: NewlineMode::from_reg(p.newline),
            echo_mode: p.echo_mode,
            time_fmt: if p.time_fmt.is_empty() {
                def.time_fmt
            } else {
                p.time_fmt
            },
            ..SerialConfig::default()
        };

        let def_net = NetConfig::default();
        let net_cfg = NetConfig {
            protocol: match p.net_protocol.as_str() {
                "tcp_server" => NetProtocol::TcpServer,
                "udp_client" => NetProtocol::UdpClient,
                "udp_server" => NetProtocol::UdpServer,
                "ssh" => NetProtocol::Ssh,
                "telnet" => NetProtocol::Telnet,
                "websocket" => NetProtocol::WebSocket,
                _ => NetProtocol::TcpClient,
            },
            host: if p.net_host.is_empty() {
                def_net.host
            } else {
                p.net_host
            },
            port: if p.net_port > 0 {
                p.net_port
            } else {
                def_net.port
            },
            local_port: p.net_local_port,
            udp_broadcast: p.net_udp_broadcast,
            multicast_addr: p.net_multicast_addr,
            idle_timeout_secs: p.net_idle_timeout_secs,
            ssh_user: if p.net_ssh_user.is_empty() {
                def_net.ssh_user
            } else {
                p.net_ssh_user
            },
            ssh_password: p.net_ssh_password,
            ssh_key_path: p.net_ssh_key_path,
            ..def_net
        };

        let formatter = OutputFormatter::new(
            p.timestamp,
            serial_cfg.time_fmt.clone(),
            serial_cfg.out_charset.new_decoder(),
        );
        let init_box_h = p.input_box_height.max(2);
        let init_panel_h = init_box_h.min(th).max(2u16.min(th));
        let init_term_h = th.saturating_sub(init_panel_h).max(1);
        let effective_sb = if p.scrollback_lines == 0 {
            usize::MAX
        } else {
            p.scrollback_lines
        };
        let term_parser = vt100::Parser::new(
            NonZeroU16::new(init_term_h).expect("non-zero"),
            NonZeroU16::new(tw.saturating_sub(1).max(1)).expect("non-zero"),
            effective_sb,
        );
        Self {
            is_network: p.is_network,
            serial_cfg,
            net_cfg,
            transport: None,
            connecting: None,
            pins: PinState::default(),
            net_clients: 0,
            timestamp: p.timestamp,
            auto_reconnect: p.auto_reconnect,
            repeat_send: p.repeat_send,
            repeat_interval_ms: p.repeat_interval_ms.max(10),
            scrollback_lines: p.scrollback_lines,
            next_repeat_at: None,
            log_file: None,
            rx_bytes: 0,
            tx_bytes: 0,
            show_transfer_rate: false,
            rx_rate_bps: 0,
            tx_rate_bps: 0,
            last_rate_rx: 0,
            last_rate_tx: 0,
            last_rate_tick: Instant::now(),
            next_reconnect_at: None,
            last_notice: String::new(),
            in_settings: true,
            show_input_box: p.show_input_box,
            wt_integrated: crate::integration::is_integrated(
                crate::integration::IntegrationTarget::WindowsTerminal,
            ),
            vscode_integrated: crate::integration::is_integrated(
                crate::integration::IntegrationTarget::VsCode,
            ),
            update_status: updater::UpdateStatus::Idle,
            update_rx: None,
            panel_collapsed: false,
            input_box_height: init_box_h,
            focus_input_in_split: false,
            focus_terminal: false,
            resizing_input_box: false,
            dragging_scrollbar: None,
            pressed_btn: None,
            press_origin_btn: None,
            button_flash: None,
            mouse_resize_cursor: false,
            input_scroll: 0,
            input_follow_bottom: true,
            pre_input_history: Vec::new(),
            pre_history_idx: None,
            active_tab: SettingsTab::Connection,
            selected_item: SettingItem::TransportMode,
            last_toggle_click: None,
            settings_scroll: 0,
            dropdown: None,
            editing_item: None,
            edit_buf: String::new(),
            edit_cursor: 0,
            should_quit: false,
            language_mode: LanguageMode::parse(&p.language),
            spinner_idx: 0,
            last_spinner_tick: Instant::now(),
            title_dirty: true,
            term_parser,
            term_sel: None,
            term_sel_anchor: None,
            term_sel_anchor_span: None,
            term_sel_mode: TermSelMode::Char,
            term_sel_drag_pos: None,
            selecting_terminal: false,
            selecting_input: false,
            last_click_info: None,
            last_input_char_at: None,
            paste_burst_pending_search: false,
            pre_input_buf: String::new(),
            pre_input_cursor: 0,
            pre_input_sel_anchor: None,
            pre_input_kill_buf: String::new(),
            search_open: false,
            search_regex: false,
            search_case_sensitive: false,
            search_filter: false,
            search_regex_err: false,
            search_matches: Vec::new(),
            filter_lines: Vec::new(),
            filter_scroll: 0,
            search_idx: None,
            search_max_sb: 0,
            term_max_sb: 0,
            search_dirty: false,
            last_search_at: Instant::now(),
            zmodem: None,
            xymodem: None,
            pending_dialog: None,
            rx_zmodem_tail: Vec::new(),
            cached_ports,
            last_port_scan: Instant::now(),
            last_log_flush: Instant::now(),
            formatter,
        }
    }

    fn save_config(&self) {
        let net_proto = match self.net_cfg.protocol {
            NetProtocol::TcpClient => "tcp_client",
            NetProtocol::TcpServer => "tcp_server",
            NetProtocol::UdpClient => "udp_client",
            NetProtocol::UdpServer => "udp_server",
            NetProtocol::Ssh => "ssh",
            NetProtocol::Telnet => "telnet",
            NetProtocol::WebSocket => "websocket",
        };
        let cfg = PersistedConfig {
            is_network: self.is_network,
            port_name: self.serial_cfg.port_name.clone(),
            baud_rate: self.serial_cfg.baud_rate,
            data_bits: self.serial_cfg.data_bits.to_u32(),
            parity: self.serial_cfg.parity.to_reg(),
            stop_bits: self.serial_cfg.stop_bits.to_reg(),
            flow_control: self.serial_cfg.flow_control.to_reg(),
            charset: self.serial_cfg.out_charset.label().to_string(),
            in_charset: self.serial_cfg.in_charset.label().to_string(),
            time_fmt: self.serial_cfg.time_fmt.clone(),
            newline: self.serial_cfg.newline.to_reg(),
            echo_mode: self.serial_cfg.echo_mode,
            net_protocol: net_proto.to_string(),
            net_host: self.net_cfg.host.clone(),
            net_port: self.net_cfg.port,
            net_local_port: self.net_cfg.local_port,
            net_udp_broadcast: self.net_cfg.udp_broadcast,
            net_multicast_addr: self.net_cfg.multicast_addr.clone(),
            net_idle_timeout_secs: self.net_cfg.idle_timeout_secs,
            net_ssh_user: self.net_cfg.ssh_user.clone(),
            net_ssh_password: self.net_cfg.ssh_password.clone(),
            net_ssh_key_path: self.net_cfg.ssh_key_path.clone(),
            timestamp: self.timestamp,
            auto_reconnect: self.auto_reconnect,
            show_input_box: self.show_input_box,
            repeat_send: self.repeat_send,
            repeat_interval_ms: self.repeat_interval_ms,
            scrollback_lines: self.scrollback_lines,
            input_box_height: self.input_box_height,
            language: self.language_mode.as_str().to_string(),
        };
        cfg.save();
    }

    fn prev_word_boundary(s: &str, idx: usize) -> usize {
        let mut new_idx = idx.min(s.len());
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        while let Some((pi, ch)) = s[..new_idx].char_indices().next_back() {
            if !ch.is_whitespace() {
                break;
            }
            new_idx = pi;
        }
        if let Some((_, last_ch)) = s[..new_idx].char_indices().next_back() {
            let target_word = is_word(last_ch);
            while let Some((pi, ch)) = s[..new_idx].char_indices().next_back() {
                if ch.is_whitespace() || is_word(ch) != target_word {
                    break;
                }
                new_idx = pi;
            }
        }
        new_idx
    }

    fn next_word_boundary(s: &str, idx: usize) -> usize {
        let mut new_idx = idx.min(s.len());
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        while let Some(ch) = s[new_idx..].chars().next() {
            if !ch.is_whitespace() {
                break;
            }
            new_idx += ch.len_utf8();
        }
        if let Some(first_ch) = s[new_idx..].chars().next() {
            let target_word = is_word(first_ch);
            while let Some(ch) = s[new_idx..].chars().next() {
                if ch.is_whitespace() || is_word(ch) != target_word {
                    break;
                }
                new_idx += ch.len_utf8();
            }
        }
        new_idx
    }

    pub fn pre_input_selection(&self) -> Option<(usize, usize)> {
        let anchor = self.pre_input_sel_anchor?;
        let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
        let a = anchor.min(self.pre_input_buf.len());
        if a == cur {
            None
        } else {
            Some((a.min(cur), a.max(cur)))
        }
    }

    fn pre_input_delete_selection(&mut self) -> bool {
        let Some((s, e)) = self.pre_input_selection() else {
            return false;
        };
        self.pre_input_buf.drain(s..e);
        self.pre_input_cursor = s;
        self.pre_input_sel_anchor = None;
        true
    }

    fn pre_input_insert_str(&mut self, s: &str) {
        self.pre_input_delete_selection();
        let idx = self.pre_input_cursor.min(self.pre_input_buf.len());
        self.pre_input_buf.insert_str(idx, s);
        self.pre_input_cursor = idx + s.len();
        self.pre_history_idx = None;
        self.input_follow_bottom = true;
        if self.search_open {
            self.recompute_search();
        }
    }

    fn pre_input_backspace(&mut self) {
        let deleted = if self.pre_input_delete_selection() {
            true
        } else {
            let idx = self.pre_input_cursor.min(self.pre_input_buf.len());
            let prev = ui::prev_grapheme_boundary(&self.pre_input_buf, idx);
            if prev < idx {
                self.pre_input_buf.drain(prev..idx);
                self.pre_input_cursor = prev;
                true
            } else {
                false
            }
        };
        self.pre_history_idx = None;
        self.input_follow_bottom = true;
        if deleted && self.search_open {
            self.recompute_search();
        }
    }

    fn pre_input_delete(&mut self) {
        let deleted = if self.pre_input_delete_selection() {
            true
        } else {
            let idx = self.pre_input_cursor.min(self.pre_input_buf.len());
            let next = ui::next_grapheme_boundary(&self.pre_input_buf, idx);
            if next > idx {
                self.pre_input_buf.drain(idx..next);
                true
            } else {
                false
            }
        };
        self.pre_history_idx = None;
        self.input_follow_bottom = true;
        if deleted && self.search_open {
            self.recompute_search();
        }
    }

    fn pre_input_delete_prev_word(&mut self) {
        let deleted = if self.pre_input_delete_selection() {
            true
        } else {
            let idx = self.pre_input_cursor.min(self.pre_input_buf.len());
            if idx == 0 {
                false
            } else {
                let new_idx = Self::prev_word_boundary(&self.pre_input_buf, idx);
                if new_idx < idx {
                    self.pre_input_buf.drain(new_idx..idx);
                    self.pre_input_cursor = new_idx;
                    true
                } else {
                    false
                }
            }
        };
        self.pre_history_idx = None;
        self.input_follow_bottom = true;
        if deleted && self.search_open {
            self.recompute_search();
        }
    }

    fn pre_input_delete_next_word(&mut self) {
        let deleted = if self.pre_input_delete_selection() {
            true
        } else {
            let idx = self.pre_input_cursor.min(self.pre_input_buf.len());
            if idx >= self.pre_input_buf.len() {
                false
            } else {
                let new_idx = Self::next_word_boundary(&self.pre_input_buf, idx);
                if new_idx > idx {
                    self.pre_input_buf.drain(idx..new_idx);
                    true
                } else {
                    false
                }
            }
        };
        self.pre_history_idx = None;
        self.input_follow_bottom = true;
        if deleted && self.search_open {
            self.recompute_search();
        }
    }

    fn pre_input_kill_line_start(&mut self) {
        if self.pre_input_delete_selection() {
            self.pre_history_idx = None;
            self.input_follow_bottom = true;
            if self.search_open {
                self.recompute_search();
            }
            return;
        }
        let idx = self.pre_input_cursor.min(self.pre_input_buf.len());
        let line_start = self.pre_input_buf[..idx].rfind('\n').map_or(0, |p| p + 1);
        if line_start < idx {
            self.pre_input_kill_buf = self.pre_input_buf.drain(line_start..idx).collect();
            self.pre_input_cursor = line_start;
            self.pre_history_idx = None;
            self.input_follow_bottom = true;
            if self.search_open {
                self.recompute_search();
            }
        } else if idx > 0 {
            self.pre_input_kill_buf = self.pre_input_buf.drain((idx - 1)..idx).collect();
            self.pre_input_cursor = idx - 1;
            self.pre_history_idx = None;
            self.input_follow_bottom = true;
            if self.search_open {
                self.recompute_search();
            }
        }
    }

    fn pre_input_kill_line_end(&mut self) {
        if self.pre_input_delete_selection() {
            self.pre_history_idx = None;
            self.input_follow_bottom = true;
            if self.search_open {
                self.recompute_search();
            }
            return;
        }
        let idx = self.pre_input_cursor.min(self.pre_input_buf.len());
        if idx >= self.pre_input_buf.len() {
            return;
        }
        let line_end = self.pre_input_buf[idx..]
            .find('\n')
            .map_or(self.pre_input_buf.len(), |p| idx + p);
        let kill_end = if line_end == idx && self.pre_input_buf[idx..].starts_with('\n') {
            idx + 1
        } else {
            line_end
        };
        if kill_end > idx {
            self.pre_input_kill_buf = self.pre_input_buf.drain(idx..kill_end).collect();
            self.pre_history_idx = None;
            self.input_follow_bottom = true;
            if self.search_open {
                self.recompute_search();
            }
        }
    }

    fn pre_input_yank(&mut self) {
        if !self.pre_input_kill_buf.is_empty() {
            let text = self.pre_input_kill_buf.clone();
            self.pre_input_insert_str(&text);
        }
    }

    fn pre_input_move_vertical(&mut self, delta: isize, extend_sel: bool) -> bool {
        let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
        let line_start = self.pre_input_buf[..cur].rfind('\n').map_or(0, |p| p + 1);
        let line_end = self.pre_input_buf[cur..]
            .find('\n')
            .map_or(self.pre_input_buf.len(), |p| cur + p);
        let col_w = unicode_width::UnicodeWidthStr::width(&self.pre_input_buf[line_start..cur]);
        let (target_start, target_end) = if delta < 0 {
            if line_start == 0 {
                return false;
            }
            let prev_end = line_start - 1;
            let prev_start = self.pre_input_buf[..prev_end]
                .rfind('\n')
                .map_or(0, |p| p + 1);
            (prev_start, prev_end)
        } else {
            if line_end >= self.pre_input_buf.len() {
                return false;
            }
            let next_start = line_end + 1;
            let next_end = self.pre_input_buf[next_start..]
                .find('\n')
                .map_or(self.pre_input_buf.len(), |p| next_start + p);
            (next_start, next_end)
        };
        let mut w = 0usize;
        let mut new_cur = target_end;
        for (rel_b, ch) in self.pre_input_buf[target_start..target_end].char_indices() {
            let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if w + cw > col_w {
                new_cur = target_start + rel_b;
                break;
            }
            w += cw;
        }
        self.pre_input_move_cursor(new_cur, extend_sel);
        true
    }

    fn pre_input_clear(&mut self) {
        self.pre_input_buf.clear();
        self.pre_input_cursor = 0;
        self.pre_input_sel_anchor = None;
        self.pre_history_idx = None;
        self.input_scroll = 0;
        self.input_follow_bottom = true;
        if self.search_open {
            self.recompute_search();
        }
    }

    fn pre_input_move_cursor(&mut self, new_pos: usize, extend_sel: bool) {
        let old = self.pre_input_cursor.min(self.pre_input_buf.len());
        let clamped = new_pos.min(self.pre_input_buf.len());
        if extend_sel {
            if self.pre_input_sel_anchor.is_none() {
                self.pre_input_sel_anchor = Some(old);
            }
        } else {
            self.pre_input_sel_anchor = None;
        }
        self.pre_input_cursor = clamped;
        self.input_follow_bottom = true;
    }

    fn copy_pre_input_selection(&mut self) {
        if let Some((s, e)) = self.pre_input_selection() {
            write_clipboard(&self.pre_input_buf[s..e]);
        }
    }

    fn record_click_count(&mut self, col: u16, row: u16) -> u8 {
        let now = Instant::now();
        let count = match self.last_click_info {
            Some((lc, lr, lt, cnt))
                if now.duration_since(lt) <= Duration::from_millis(400)
                    && lc.abs_diff(col) <= 1
                    && lr == row =>
            {
                if cnt >= 3 { 1 } else { cnt + 1 }
            }
            _ => 1,
        };
        self.last_click_info = Some((col, row, now, count));
        count
    }

    fn word_range_at(s: &str, byte_pos: usize) -> (usize, usize) {
        let pos = byte_pos.min(s.len());
        let is_word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '-' | ':');
        let mut start = pos;
        let mut end = pos;
        if let Some(ch) = s[pos..].chars().next() {
            let target = is_word(ch);
            while start > 0 {
                if let Some((pi, pc)) = s[..start].char_indices().next_back()
                    && !pc.is_whitespace()
                    && is_word(pc) == target
                {
                    start = pi;
                } else {
                    break;
                }
            }
            while end < s.len() {
                if let Some(nc) = s[end..].chars().next()
                    && !nc.is_whitespace()
                    && is_word(nc) == target
                {
                    end += nc.len_utf8();
                } else {
                    break;
                }
            }
        }
        (start, end)
    }

    fn input_byte_at(&self, col: u16, row: u16, hitmap: &HitMap) -> Option<usize> {
        let ta = hitmap.input_text_area?;
        if hitmap.input_line_ranges.is_empty() {
            return Some(self.pre_input_buf.len());
        }
        let rel_r = row.saturating_sub(ta.y) as usize;
        let line_idx = rel_r.min(hitmap.input_line_ranges.len() - 1);
        let (seg_start, seg_end) = hitmap.input_line_ranges[line_idx];
        let len = self.pre_input_buf.len();
        let seg_start = self.pre_input_buf.floor_char_boundary(seg_start.min(len));
        let seg_end = self.pre_input_buf.floor_char_boundary(seg_end.min(len));
        let target_x = col.saturating_sub(ta.x + 2) as usize;
        let mut w = 0usize;
        let sub = &self.pre_input_buf[seg_start..seg_end];
        let mut rel_b = 0usize;
        while rel_b < sub.len() {
            let next_rel = ui::next_grapheme_boundary(sub, rel_b);
            let cw = ui::display_width(&sub[rel_b..next_rel]);
            if w + cw > target_x {
                return Some(seg_start + rel_b);
            }
            w += cw;
            rel_b = next_rel;
        }
        Some(seg_end)
    }

    fn clear_search_results(&mut self) {
        self.search_matches.clear();
        self.filter_lines.clear();
        self.filter_scroll = 0;
        self.search_idx = None;
        self.search_regex_err = false;
    }

    fn recompute_search(&mut self) {
        self.clear_search_results();
        if self.pre_input_buf.is_empty() {
            return;
        }
        let pattern = if self.search_regex {
            std::borrow::Cow::Borrowed(self.pre_input_buf.as_str())
        } else {
            std::borrow::Cow::Owned(regex::escape(&self.pre_input_buf))
        };
        let Ok(re) = regex::RegexBuilder::new(&pattern)
            .case_insensitive(!self.search_case_sensitive)
            .build()
        else {
            self.search_regex_err = true;
            return;
        };

        let (rows_nz, cols_nz) = self.term_parser.screen().size();
        let rows = rows_nz.get();
        let cols = cols_nz.get();

        let orig_sb = self.term_parser.screen().scrollback();
        self.term_parser.screen_mut().set_scrollback(usize::MAX);
        let max_sb = self.term_parser.screen().scrollback();
        self.search_max_sb = max_sb;
        let total_rows = max_sb + rows as usize;
        let step = rows as usize;

        let mut line = String::with_capacity(cols as usize * 2);
        let mut byte_to_col: Vec<u16> = Vec::with_capacity(cols as usize * 2);
        let mut row_spans: Vec<(u16, u16)> = Vec::new();

        // Walk screen pages from top (max_sb) down to bottom (0) so abs_row is ascending
        let mut page_sb = max_sb;
        loop {
            self.term_parser.screen_mut().set_scrollback(page_sb);
            let screen = self.term_parser.screen();
            let base_abs = max_sb.saturating_sub(page_sb);
            for r in 0..rows {
                let abs_r = base_abs + r as usize;
                if abs_r >= total_rows {
                    break;
                }
                if !self
                    .search_matches
                    .last()
                    .is_none_or(|m| m.abs_row < abs_r)
                {
                    continue;
                }
                line.clear();
                byte_to_col.clear();
                row_spans.clear();
                for c in 0..cols {
                    if let Some(cell) = screen.cell(r, c) {
                        if cell.is_wide_continuation() {
                            continue;
                        }
                        let txt = cell.contents();
                        if txt.is_empty() {
                            line.push(' ');
                            byte_to_col.push(c);
                        } else {
                            for _ in 0..txt.len() {
                                byte_to_col.push(c);
                            }
                            line.push_str(txt);
                        }
                    } else {
                        line.push(' ');
                        byte_to_col.push(c);
                    }
                }
                let first_idx = self.search_matches.len();
                for m in re.find_iter(&line) {
                    if m.start() == m.end() {
                        continue;
                    }
                    let start_b = m.start();
                    let end_b = m.end() - 1;
                    if let (Some(&cs), Some(&ce)) =
                        (byte_to_col.get(start_b), byte_to_col.get(end_b))
                    {
                        self.search_matches.push(SearchMatch {
                            abs_row: abs_r,
                            col_start: cs,
                            col_end: ce,
                        });
                        if self.search_filter {
                            row_spans.push((cs, ce));
                        }
                    }
                }
                if self.search_filter && !row_spans.is_empty() {
                    self.filter_lines.push(FilterLine {
                        text: line.trim_end().to_string(),
                        first_match_idx: first_idx,
                        matches: row_spans.clone(),
                    });
                }
            }
            if page_sb == 0 {
                break;
            }
            page_sb = page_sb.saturating_sub(step);
        }

        if !self.search_matches.is_empty() {
            let last = self.search_matches.len() - 1;
            self.jump_to_search_match(last);
        } else {
            self.term_parser.screen_mut().set_scrollback(orig_sb);
        }
    }

    fn jump_to_search_match(&mut self, idx: usize) {
        if idx >= self.search_matches.len() {
            return;
        }
        self.search_idx = Some(idx);
        let rows = self.term_parser.screen().size().0.get() as usize;
        if self.search_filter && !self.filter_lines.is_empty() {
            if let Some(line_pos) = self
                .filter_lines
                .iter()
                .position(|fl| idx >= fl.first_match_idx && idx < fl.first_match_idx + fl.matches.len())
            {
                let total = self.filter_lines.len();
                let from_bottom = total.saturating_sub(1 + line_pos);
                let half = rows / 2;
                let max_scroll = total.saturating_sub(rows);
                self.filter_scroll = from_bottom.saturating_sub(half).min(max_scroll);
            }
            return;
        }
        let m = self.search_matches[idx];
        let half = rows / 2;
        let target_sb = self
            .search_max_sb
            .saturating_add(half)
            .saturating_sub(m.abs_row);
        self.term_parser.screen_mut().set_scrollback(target_sb);
    }

    fn step_search(&mut self, delta: isize) {
        let len = self.search_matches.len();
        if len == 0 {
            return;
        }
        let cur = self.search_idx.unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        self.jump_to_search_match(next);
    }

    fn feed_terminal(&mut self, bytes: &[u8]) {
        let prev_sb = self.term_parser.screen().scrollback();
        let prev_sb_len = self.term_parser.screen().scrollback_len();
        self.term_parser.process(bytes);
        let new_sb_len = self.term_parser.screen().scrollback_len();
        let scrolled = new_sb_len.saturating_sub(prev_sb_len) as isize;
        if scrolled > 0 {
            let min_row = -(self.term_parser.screen().scrollback_capacity() as isize);
            if let Some((a, b)) = self.term_sel.as_mut() {
                a.1 -= scrolled;
                b.1 -= scrolled;
                if a.1 < min_row && b.1 < min_row {
                    self.term_sel = None;
                }
            }
            if let Some(anchor) = self.term_sel_anchor.as_mut() {
                anchor.1 -= scrolled;
            }
            if let Some((a, b)) = self.term_sel_anchor_span.as_mut() {
                a.1 -= scrolled;
                b.1 -= scrolled;
            }
        }
        if prev_sb > 0 || self.term_sel.is_some() || self.selecting_terminal {
            let target_sb = prev_sb.saturating_add(scrolled.max(0) as usize);
            self.term_parser.screen_mut().set_scrollback(target_sb);
        } else {
            self.term_parser.screen_mut().set_scrollback(0);
        }
        if self.search_open {
            self.search_dirty = true;
        }
    }

    fn sync_term_size(&mut self, tw: u16, th: u16) {
        let term_h = NonZeroU16::new(self.term_height(tw, th)).expect("non-zero");
        let term_w = NonZeroU16::new(tw.saturating_sub(1).max(1)).expect("non-zero");
        let (cur_h, cur_w) = self.term_parser.screen().size();
        if cur_h != term_h || cur_w != term_w {
            self.term_parser.screen_mut().set_size(term_h, term_w);
            self.clear_term_selection();
        }
    }

    fn refresh_term_max_sb(&mut self) {
        let orig = self.term_parser.screen().scrollback();
        self.term_parser.screen_mut().set_scrollback(usize::MAX);
        self.term_max_sb = self.term_parser.screen().scrollback();
        self.term_parser.screen_mut().set_scrollback(orig);
    }

    fn trigger_update_action(&mut self) {
        use crate::updater::{UpdateEvent, UpdateStatus};
        match self.update_status.clone() {
            UpdateStatus::Checking | UpdateStatus::Downloading(_) => {}
            UpdateStatus::Available { version, url } => {
                let (tx, rx) = mpsc::channel();
                self.update_status = UpdateStatus::Downloading(version.clone());
                self.update_rx = Some(rx);
                self.last_notice = format!("正在下载更新 {version}...");
                thread::spawn(move || {
                    let res = crate::updater::download_and_replace(&url, &version);
                    let _ = tx.send(UpdateEvent::Downloaded(res));
                });
            }
            _ => {
                let (tx, rx) = mpsc::channel();
                self.update_status = UpdateStatus::Checking;
                self.update_rx = Some(rx);
                self.last_notice = "正在检查更新...".to_string();
                thread::spawn(move || {
                    let res = crate::updater::check_latest_release();
                    let _ = tx.send(UpdateEvent::Checked(res));
                });
            }
        }
        self.title_dirty = true;
    }

    fn run_integration(&mut self, target: crate::integration::IntegrationTarget, install: bool) {
        match crate::integration::integrate(target, install) {
            Ok(msg) | Err(msg) => {
                self.last_notice = msg;
            }
        }
        self.wt_integrated = crate::integration::is_integrated(
            crate::integration::IntegrationTarget::WindowsTerminal,
        );
        self.vscode_integrated =
            crate::integration::is_integrated(crate::integration::IntegrationTarget::VsCode);
        self.title_dirty = true;
    }

    fn cancel_transfer(&mut self) {
        if let Some(mut zm) = self.zmodem.take() {
            let mut to_send = Vec::new();
            zm.abort(|b| to_send.push(b));
            for pkt in to_send {
                if let Some(t) = &self.transport {
                    let _ = t.send(pkt);
                }
            }
            self.last_notice = "ZMODEM 传输已取消".to_string();
        }
        if let Some(mut xy) = self.xymodem.take() {
            let mut to_send = Vec::new();
            xy.abort(|b| to_send.push(b));
            for pkt in to_send {
                if let Some(t) = &self.transport {
                    let _ = t.send(pkt);
                }
            }
            self.last_notice = "文件传输已取消".to_string();
        }
        self.title_dirty = true;
    }

    fn pump_zmodem(&mut self, incoming: &[u8]) -> (Vec<u8>, bool) {
        let Some(mut zm) = self.zmodem.take() else {
            return (incoming.to_vec(), false);
        };
        let mut to_send: Vec<Vec<u8>> = Vec::new();
        let outcome = zm.pump(incoming, |bytes| {
            to_send.push(bytes);
        });
        let sent_any = !to_send.is_empty();
        for pkt in to_send {
            let len = pkt.len() as u64;
            if let Some(t) = &self.transport
                && t.send(pkt).is_ok()
            {
                self.tx_bytes = self.tx_bytes.saturating_add(len);
            }
        }
        match outcome {
            ZmodemOutcome::Continue => {
                let status = zm.status_text();
                let changed = sent_any || self.last_notice != status;
                if changed {
                    self.last_notice = status;
                    self.title_dirty = true;
                }
                self.zmodem = Some(zm);
                (Vec::new(), changed)
            }
            ZmodemOutcome::Done { notice, leftover } => {
                self.last_notice = notice.clone();
                self.title_dirty = true;
                (leftover, true)
            }
        }
    }

    fn start_zmodem_send(&mut self, path: &std::path::Path, wake_remote: bool) {
        if !self.is_connected() {
            self.last_notice = "未连接".to_string();
            self.title_dirty = true;
            return;
        }
        if self.zmodem.is_some() || self.xymodem.is_some() {
            self.last_notice = "已有文件传输进行中".to_string();
            self.title_dirty = true;
            return;
        }
        match ZmodemSession::new_send(path) {
            Ok((zm, name, total)) => {
                if wake_remote {
                    let mut cmd = b"rz".to_vec();
                    cmd.extend_from_slice(self.serial_cfg.newline.bytes());
                    let cmd_len = cmd.len() as u64;
                    if let Some(t) = &self.transport
                        && t.send(cmd).is_ok()
                    {
                        self.tx_bytes = self.tx_bytes.saturating_add(cmd_len);
                    }
                    self.last_notice = format!("ZMODEM 准备发送 {name} ({total}B)，已发送 rz 唤醒对端...");
                } else {
                    self.last_notice = format!("ZMODEM 准备发送 {name} ({total}B)，等待对端就绪...");
                }
                self.title_dirty = true;
                self.zmodem = Some(zm);
                let _ = self.pump_zmodem(&[]);
            }
            Err(e) => {
                self.last_notice = e;
                self.title_dirty = true;
            }
        }
    }

    fn pump_xymodem(&mut self, incoming: &[u8]) -> bool {
        let Some(mut xy) = self.xymodem.take() else {
            return false;
        };
        let mut to_send: Vec<Vec<u8>> = Vec::new();
        let outcome = xy.pump(incoming, |bytes| {
            to_send.push(bytes);
        });
        let sent_any = !to_send.is_empty();
        for pkt in to_send {
            let len = pkt.len() as u64;
            if let Some(t) = &self.transport
                && t.send(pkt).is_ok()
            {
                self.tx_bytes = self.tx_bytes.saturating_add(len);
            }
        }
        match outcome {
            XyOutcome::Continue => {
                let status = xy.status_text();
                let changed = sent_any || self.last_notice != status;
                if changed {
                    self.last_notice = status;
                    self.title_dirty = true;
                }
                self.xymodem = Some(xy);
                changed
            }
            XyOutcome::Done(notice) => {
                self.last_notice = notice.clone();
                self.title_dirty = true;
                true
            }
        }
    }

    fn start_zmodem_receive(&mut self, save_path: std::path::PathBuf) {
        if !self.is_connected() {
            self.last_notice = "未连接".to_string();
            self.title_dirty = true;
            return;
        }
        if self.zmodem.is_some() || self.xymodem.is_some() {
            self.last_notice = "已有文件传输进行中".to_string();
            self.title_dirty = true;
            return;
        }
        match ZmodemSession::new_receive_to(save_path) {
            Ok(zm) => {
                self.zmodem = Some(zm);
                self.pump_zmodem(&[]);
                self.last_notice = "ZMODEM 等待接收...".to_string();
                self.title_dirty = true;
            }
            Err(e) => {
                self.last_notice = e;
            }
        }
    }

    fn start_xymodem_send(&mut self, proto: XyProtocol, path: &std::path::Path) {
        if !self.is_connected() {
            self.last_notice = "未连接".to_string();
            self.title_dirty = true;
            return;
        }
        if self.zmodem.is_some() || self.xymodem.is_some() {
            self.last_notice = "已有文件传输进行中".to_string();
            self.title_dirty = true;
            return;
        }
        match XyModemSession::new_send(proto, path) {
            Ok(xy) => {
                self.last_notice = format!("{} 等待对端就绪...", proto.label());
                self.title_dirty = true;
                self.xymodem = Some(xy);
                let _ = self.pump_xymodem(&[]);
            }
            Err(e) => {
                self.last_notice = e;
                self.title_dirty = true;
            }
        }
    }

    fn start_xymodem_receive(&mut self, proto: XyProtocol, save_path: std::path::PathBuf) {
        if !self.is_connected() {
            self.last_notice = "未连接".to_string();
            self.title_dirty = true;
            return;
        }
        if self.zmodem.is_some() || self.xymodem.is_some() {
            self.last_notice = "已有文件传输进行中".to_string();
            self.title_dirty = true;
            return;
        }
        match XyModemSession::new_receive(proto, save_path) {
            Ok(xy) => {
                self.last_notice = format!("{} 等待发送端开始...", proto.label());
                self.title_dirty = true;
                self.xymodem = Some(xy);
                let _ = self.pump_xymodem(&[]);
            }
            Err(e) => {
                self.last_notice = e;
                self.title_dirty = true;
            }
        }
    }

    fn copy_selection(&mut self, sel: ((u16, isize), (u16, isize))) {
        let text = ui::extract_selection_text(self.term_parser.screen_mut(), sel);
        if text.is_empty() {
            return;
        }
        if write_clipboard(&text) {
            self.last_notice = "已复制选中内容".to_string();
            self.title_dirty = true;
        }
    }

    fn term_pos_at(&self, col: u16, row: u16, hitmap: &HitMap) -> (u16, isize) {
        let (term_rows, term_cols) = self.term_parser.screen().size();
        let c = col
            .saturating_sub(hitmap.term_area.x)
            .min(term_cols.get().saturating_sub(1));
        let vis_r = row
            .saturating_sub(hitmap.term_area.y)
            .min(term_rows.get().saturating_sub(1));
        let sb = self.term_parser.screen().scrollback() as isize;
        (c, vis_r as isize - sb)
    }

    fn word_span_at(&mut self, col: u16, live_r: isize, max_c: u16) -> ((u16, isize), (u16, isize)) {
        let row_str = ui::extract_selection_text(
            self.term_parser.screen_mut(),
            ((0, live_r), (max_c, live_r)),
        );
        let mut byte_at_c = row_str.len();
        let mut col_w = 0usize;
        for (bi, ch) in row_str.char_indices() {
            let cw = ui::char_display_width(ch);
            if col_w + cw > col as usize {
                byte_at_c = bi;
                break;
            }
            col_w += cw;
        }
        let (sb, eb) = Self::word_range_at(&row_str, byte_at_c);
        let sc = ui::display_width(&row_str[..sb]) as u16;
        let ec = ui::display_width(&row_str[..eb])
            .saturating_sub(1)
            .max(sc as usize) as u16;
        ((sc.min(max_c), live_r), (ec.min(max_c), live_r))
    }

    fn update_term_selection_at(&mut self, col: u16, row: u16, hitmap: &HitMap) {
        let pos = self.term_pos_at(col, row, hitmap);
        let max_c = self.term_parser.screen().size().1.get().saturating_sub(1);
        match self.term_sel_mode {
            TermSelMode::Char => {
                if let Some(anchor) = self.term_sel_anchor {
                    self.term_sel = Some((anchor, pos));
                }
            }
            TermSelMode::Word => {
                if let Some((a_start, a_end)) = self.term_sel_anchor_span {
                    let cur_word = self.word_span_at(pos.0, pos.1, max_c);
                    let p_key = (pos.1, pos.0);
                    if p_key < (a_start.1, a_start.0) {
                        self.term_sel = Some((cur_word.0, a_end));
                    } else if p_key > (a_end.1, a_end.0) {
                        self.term_sel = Some((a_start, cur_word.1));
                    } else {
                        self.term_sel = Some((a_start, a_end));
                    }
                }
            }
            TermSelMode::Line => {
                if let Some((a_start, a_end)) = self.term_sel_anchor_span {
                    if pos.1 < a_start.1 {
                        self.term_sel = Some(((0, pos.1), a_end));
                    } else if pos.1 > a_end.1 {
                        self.term_sel = Some((a_start, (max_c, pos.1)));
                    } else {
                        self.term_sel = Some((a_start, a_end));
                    }
                }
            }
        }
    }

    fn scroll_terminal_by(&mut self, delta: isize) {
        let cur = self.term_parser.screen().scrollback();
        let next = if delta >= 0 {
            cur.saturating_add(delta as usize)
        } else {
            cur.saturating_sub((-delta) as usize)
        };
        self.term_parser.screen_mut().set_scrollback(next);
    }

    fn edge_scroll_delta(&self, row: u16, hitmap: &HitMap) -> isize {
        let top = hitmap.term_area.y;
        let bottom = hitmap.term_area.y.saturating_add(hitmap.term_area.height);
        if row < top {
            return ((top - row) as isize).clamp(1, 3);
        }
        if row >= bottom {
            return -(((row - bottom + 1) as isize).clamp(1, 3));
        }
        if hitmap.term_area.height >= 2 {
            let sb = self.term_parser.screen().scrollback() as isize;
            let anchor_live_r = self.term_sel_anchor.map(|a| a.1);
            if row == top {
                let top_live_r = -sb;
                if anchor_live_r.is_some_and(|ar| ar > top_live_r) {
                    return 1;
                }
            } else if row == bottom - 1 {
                let bottom_vis_r = self.term_parser.screen().size().0.get().saturating_sub(1);
                let bottom_live_r = bottom_vis_r as isize - sb;
                if anchor_live_r.is_some_and(|ar| ar < bottom_live_r) {
                    return -1;
                }
            }
        }
        0
    }

    fn tick_term_edge_scroll(&mut self, hitmap: &HitMap) -> bool {
        if !self.selecting_terminal {
            return false;
        }
        let Some((col, row)) = self.term_sel_drag_pos else {
            return false;
        };
        let delta = self.edge_scroll_delta(row, hitmap);
        if delta == 0 {
            return false;
        }
        let prev_sb = self.term_parser.screen().scrollback();
        self.scroll_terminal_by(delta);
        self.update_term_selection_at(col, row, hitmap);
        self.term_parser.screen().scrollback() != prev_sb
    }

    pub fn is_connected(&self) -> bool {
        self.transport.is_some()
    }

    pub fn connected_is_network(&self) -> Option<bool> {
        match &self.transport {
            Some(Transport::Network(_)) => Some(true),
            Some(Transport::Serial(_)) => Some(false),
            None => None,
        }
    }

    pub fn is_current_mode_connected(&self) -> bool {
        self.connected_is_network() == Some(self.is_network)
    }

    pub fn is_connecting(&self) -> bool {
        self.connecting.is_some()
    }

    pub fn is_collapsed(&self) -> bool {
        !self.in_settings && !self.show_input_box
    }

    fn reconnect_if_active(&mut self) {
        if self.is_connected() || self.is_connecting() {
            self.transport = None;
            self.connecting = None;
            self.next_reconnect_at = None;
            self.pins = PinState::default();
            self.net_clients = 0;
            self.start_connect();
        }
    }

    fn toggle_connection(&mut self) {
        if self.is_current_mode_connected() {
            self.transport = None;
            self.next_reconnect_at = None;
            self.next_repeat_at = None;
            self.pins = PinState::default();
            self.net_clients = 0;
            self.last_notice = "已断开".to_string();
            self.title_dirty = true;
            return;
        }

        if self.connecting.is_some() {
            self.connecting = None;
            self.next_reconnect_at = None;
            self.last_notice = "已取消".to_string();
            self.title_dirty = true;
            return;
        }

        self.start_connect();
    }

    fn start_connect(&mut self) {
        let (tx, rx) = mpsc::channel();
        if self.is_network {
            let mut cfg = self.net_cfg.clone();
            let (rows, cols) = self.term_parser.screen().size();
            cfg.term_rows = rows.get().max(1);
            cfg.term_cols = cols.get().max(1);
            let summary = cfg.summary();
            thread::spawn(move || {
                let res = NetworkConnection::open(&cfg)
                    .map(|conn| (Transport::Network(conn), summary));
                let _ = tx.send(res);
            });
        } else {
            let cfg = self.serial_cfg.clone();
            let summary = cfg.summary();
            thread::spawn(move || {
                let res = SerialConnection::open(&cfg)
                    .map(|conn| (Transport::Serial(conn), summary));
                let _ = tx.send(res);
            });
        }
        self.connecting = Some(rx);
        self.last_notice = "连接中...".to_string();
        self.title_dirty = true;
    }

    fn append_log(&mut self, text: &str) {
        if let Some(writer) = self.log_file.as_mut() {
            let _ = writer.write_all(text.as_bytes());
        }
    }

    fn snap_terminal_to_bottom(&mut self) {
        if self.term_parser.screen().scrollback() > 0 {
            self.term_parser.screen_mut().set_scrollback(0);
        }
    }

    fn clear_term_selection(&mut self) {
        self.term_sel = None;
        self.term_sel_anchor = None;
        self.term_sel_anchor_span = None;
    }

    fn send_terminal_input(&mut self, bytes: Vec<u8>) {
        self.snap_terminal_to_bottom();
        self.clear_term_selection();
        self.send_bytes(bytes);
    }

    fn paste_from_clipboard(&mut self) {
        if let Ok(mut cb) = Clipboard::new()
            && let Ok(text) = cb.get_text()
            && !text.is_empty()
        {
            self.handle_paste(text);
        }
    }

    fn paste_clipboard_to_terminal(&mut self) {
        let prev_focus = self.focus_terminal;
        self.focus_terminal = true;
        self.paste_from_clipboard();
        self.focus_terminal = prev_focus;
    }

    fn send_bytes(&mut self, bytes: Vec<u8>) {
        if self.transport.is_none() {
            self.last_notice = "未连接".to_string();
            self.title_dirty = true;
            return;
        }
        let len = bytes.len() as u64;
        if self.serial_cfg.echo_mode {
            let echo = self.formatter.format_bytes(&bytes);
            self.append_log(&echo);
            self.feed_terminal(echo.as_bytes());
        }
        let res = self
            .transport
            .as_ref()
            .expect("checked above")
            .send(bytes);
        match res {
            Ok(()) => {
                self.tx_bytes = self.tx_bytes.saturating_add(len);
                self.title_dirty = true;
            }
            Err(e) => {
                self.last_notice = e;
                self.title_dirty = true;
            }
        }
    }

    fn tick(&mut self) -> bool {
        let mut dirty = false;

        if self.paste_burst_pending_search
            && self
                .last_input_char_at
                .is_some_and(|t| t.elapsed() >= Duration::from_millis(80))
        {
            self.paste_burst_pending_search = false;
            if self.search_open {
                self.recompute_search();
                dirty = true;
            }
        }

        if let Some(rx) = &self.update_rx {
            match rx.try_recv() {
                Ok(updater::UpdateEvent::Checked(res)) => {
                    self.update_rx = None;
                    dirty = true;
                    match res {
                        Ok(updater::UpdateCheck::UpToDate(v)) => {
                            self.update_status = updater::UpdateStatus::UpToDate(v.clone());
                            self.last_notice = format!("当前已是最新版本 ({v})");
                        }
                        Ok(updater::UpdateCheck::Available { version, url }) => {
                            self.last_notice = format!("发现新版本 {version}，再次点击即可更新");
                            self.update_status = updater::UpdateStatus::Available { version, url };
                        }
                        Err(e) => {
                            self.last_notice = e.clone();
                            self.update_status = updater::UpdateStatus::Error(e);
                        }
                    }
                    self.title_dirty = true;
                }
                Ok(updater::UpdateEvent::Downloaded(res)) => {
                    self.update_rx = None;
                    dirty = true;
                    match res {
                        Ok(v) => {
                            self.update_status = updater::UpdateStatus::Updated(v.clone());
                            self.last_notice = format!("已更新到 {v}，请重启程序生效");
                        }
                        Err(e) => {
                            self.last_notice = e.clone();
                            self.update_status = updater::UpdateStatus::Error(e);
                        }
                    }
                    self.title_dirty = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.update_rx = None;
                }
            }
        }

        if let Some((kind, rx)) = self.pending_dialog.take() {
            match rx.try_recv() {
                Ok(Some(path)) => {
                    dirty = true;
                    match kind {
                        PendingDialog::SaveLog => {
                            match OpenOptions::new().create(true).append(true).open(&path) {
                                Ok(file) => {
                                    self.log_file = Some(BufWriter::new(file));
                                    self.last_notice = format!("保存到 {}", path.display());
                                }
                                Err(e) => {
                                    self.last_notice = format!("保存失败: {e}");
                                }
                            }
                        }
                        PendingDialog::SendZmodem => self.start_zmodem_send(&path, false),
                        PendingDialog::RecvZmodem => self.start_zmodem_receive(path),
                        PendingDialog::SendXy(proto) => self.start_xymodem_send(proto, &path),
                        PendingDialog::RecvXy(proto) => self.start_xymodem_receive(proto, path),
                        PendingDialog::SshKey => {
                            self.net_cfg.ssh_key_path = path.to_string_lossy().to_string();
                            self.save_config();
                            self.last_notice = format!("已选择私钥 {}", path.display());
                            if self.is_current_mode_connected() || self.is_connecting() {
                                self.reconnect_if_active();
                            }
                        }
                    }
                    self.title_dirty = true;
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                    dirty = true;
                    self.last_notice = "已取消文件选择".to_string();
                    self.title_dirty = true;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.pending_dialog = Some((kind, rx));
                }
            }
        }

        if let Some(rx) = &self.connecting {
            match rx.try_recv() {
                Ok(Ok((transport, summary))) => {
                    dirty = true;
                    self.connecting = None;
                    if let Transport::Serial(_conn) = &transport {
                        self.serial_cfg.save();
                    }
                    self.pins = PinState::default();
                    self.net_clients = 0;
                    // Dropping previous transport automatically disconnects the old connection
                    self.transport = Some(transport);
                    self.next_reconnect_at = None;
                    self.last_notice = format!("已连接 {summary}");
                    self.title_dirty = true;
                }
                Ok(Err(e)) => {
                    dirty = true;
                    self.connecting = None;
                    self.last_notice = e;
                    if self.auto_reconnect
                        && (!self.is_network
                            || matches!(
                                self.net_cfg.protocol,
                                NetProtocol::TcpClient
                                    | NetProtocol::Ssh
                                    | NetProtocol::Telnet
                                    | NetProtocol::WebSocket
                            ))
                    {
                        self.next_reconnect_at = Some(Instant::now() + Duration::from_secs(2));
                    }
                    self.title_dirty = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    dirty = true;
                    self.connecting = None;
                    self.title_dirty = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        let mut disconnected_msg: Option<String> = None;
        let mut rx_chunks: Vec<Vec<u8>> = Vec::new();
        let mut notices: Vec<String> = Vec::new();

        match &self.transport {
            Some(Transport::Serial(conn)) => {
                while let Ok(ev) = conn.event_rx.try_recv() {
                    dirty = true;
                    match ev {
                        SerialEvent::Data(bytes) => rx_chunks.push(bytes),
                        SerialEvent::Pins(p) => self.pins = p,
                        SerialEvent::Notice(msg) => notices.push(msg),
                        SerialEvent::Error(msg) => {
                            self.last_notice = msg.clone();
                            notices.push(msg);
                        }
                        SerialEvent::Disconnected(reason) => {
                            disconnected_msg = Some(reason);
                        }
                    }
                }
            }
            Some(Transport::Network(conn)) => {
                while let Ok(ev) = conn.event_rx.try_recv() {
                    dirty = true;
                    match ev {
                        NetEvent::Data(bytes) => rx_chunks.push(bytes),
                        NetEvent::Notice(msg) => notices.push(msg),
                        NetEvent::Error(msg) => {
                            self.last_notice = msg.clone();
                            notices.push(msg);
                        }
                        NetEvent::ClientCount(n) => self.net_clients = n,
                        NetEvent::Disconnected(reason) => {
                            disconnected_msg = Some(reason);
                        }
                    }
                }
            }
            None => {}
        }

        for chunk in rx_chunks {
            self.rx_bytes = self.rx_bytes.saturating_add(chunk.len() as u64);
            self.title_dirty = true;
            if self.xymodem.is_some() {
                self.rx_zmodem_tail.clear();
                let _ = self.pump_xymodem(&chunk);
                continue;
            }
            let normal_bytes = if self.zmodem.is_some() {
                self.rx_zmodem_tail.clear();
                self.pump_zmodem(&chunk).0
            } else {
                let tail_len = self.rx_zmodem_tail.len();
                let mut combined = std::mem::take(&mut self.rx_zmodem_tail);
                combined.extend_from_slice(&chunk);
                if let Some(idx) = find_zmodem_init(&combined) {
                    let prefix_end = idx.saturating_sub(tail_len);
                    let prefix = &chunk[..prefix_end];
                    if !prefix.is_empty() {
                        let formatted = self.formatter.format_bytes(prefix);
                        if !formatted.is_empty() {
                            self.append_log(&formatted);
                            self.feed_terminal(formatted.as_bytes());
                        }
                    }
                    match ZmodemSession::new_receive() {
                        Ok(zm) => {
                            self.last_notice = "ZMODEM 检测到传输请求，准备接收...".to_string();
                            self.title_dirty = true;
                            self.zmodem = Some(zm);
                            self.pump_zmodem(&combined[idx..]).0
                        }
                        Err(e) => {
                            self.last_notice = e;
                            Vec::new()
                        }
                    }
                } else {
                    let keep = combined.len().min(4);
                    self.rx_zmodem_tail
                        .extend_from_slice(&combined[combined.len() - keep..]);
                    chunk
                }
            };
            if !normal_bytes.is_empty() {
                let formatted = self.formatter.format_bytes(&normal_bytes);
                if !formatted.is_empty() {
                    self.append_log(&formatted);
                    self.feed_terminal(formatted.as_bytes());
                }
            }
        }

        if self.xymodem.is_some() && self.pump_xymodem(&[]) {
            dirty = true;
        }

        if self.zmodem.is_some() {
            let (leftover, changed) = self.pump_zmodem(&[]);
            if changed {
                dirty = true;
            }
            if !leftover.is_empty() {
                let formatted = self.formatter.format_bytes(&leftover);
                if !formatted.is_empty() {
                    self.append_log(&formatted);
                    self.feed_terminal(formatted.as_bytes());
                }
                dirty = true;
            }
        }

        for msg in notices {
            self.last_notice = msg;
            self.title_dirty = true;
        }

        if let Some(reason) = disconnected_msg {
            self.transport = None;
            self.next_repeat_at = None;
            self.pins = PinState::default();
            self.net_clients = 0;
            self.last_notice = reason;
            if self.auto_reconnect
                && (!self.is_network
                    || matches!(
                        self.net_cfg.protocol,
                        NetProtocol::TcpClient
                            | NetProtocol::Ssh
                            | NetProtocol::Telnet
                            | NetProtocol::WebSocket
                    ))
            {
                self.next_reconnect_at = Some(Instant::now() + Duration::from_secs(2));
            }
            self.title_dirty = true;
        }

        if self.zmodem.is_none() && self.last_port_scan.elapsed() >= Duration::from_secs(1) {
            self.last_port_scan = Instant::now();
            let new_ports = list_ports();
            if new_ports != self.cached_ports {
                self.cached_ports = new_ports;
                if self.serial_cfg.port_name.is_empty()
                    && let Some(first) = self.cached_ports.first()
                {
                    self.serial_cfg.port_name = first.port_name.clone();
                }
                dirty = true;
            }
        }

        if let Some(due) = self.next_reconnect_at
            && self.transport.is_none()
            && self.connecting.is_none()
            && Instant::now() >= due
        {
            if !self.is_network
                && !self
                    .cached_ports
                    .iter()
                    .any(|p| p.port_name.eq_ignore_ascii_case(&self.serial_cfg.port_name))
            {
                self.next_reconnect_at = Some(Instant::now() + Duration::from_millis(500));
            } else {
                dirty = true;
                self.next_reconnect_at = None;
                self.start_connect();
            }
        }

        if let Some(due) = self.next_repeat_at
            && self.repeat_send
            && self.transport.is_some()
            && Instant::now() >= due
        {
            dirty = true;
            let payload = self.pre_input_buf.clone();
            if !payload.is_empty() {
                match self.build_pre_input_bytes(&payload) {
                    Ok(bytes) if !bytes.is_empty() => self.send_bytes(bytes),
                    Ok(_) => {}
                    Err(e) => {
                        self.last_notice = e;
                        self.title_dirty = true;
                    }
                }
            }
            self.next_repeat_at =
                Instant::now().checked_add(Duration::from_millis(self.repeat_interval_ms));
        }

        if self.last_rate_tick.elapsed() >= Duration::from_secs(1) {
            let secs = self.last_rate_tick.elapsed().as_secs_f64().max(0.001);
            let new_rx = ((self.rx_bytes.saturating_sub(self.last_rate_rx)) as f64 / secs) as u64;
            let new_tx = ((self.tx_bytes.saturating_sub(self.last_rate_tx)) as f64 / secs) as u64;
            if new_rx != self.rx_rate_bps || new_tx != self.tx_rate_bps {
                self.rx_rate_bps = new_rx;
                self.tx_rate_bps = new_tx;
                if self.show_transfer_rate {
                    dirty = true;
                }
            }
            self.last_rate_rx = self.rx_bytes;
            self.last_rate_tx = self.tx_bytes;
            self.last_rate_tick = Instant::now();
        }

        if let Some((_, t)) = self.button_flash
            && t.elapsed() >= Duration::from_millis(100)
        {
            self.button_flash = None;
            dirty = true;
        }

        if self.search_open
            && self.search_dirty
            && self.last_search_at.elapsed() >= Duration::from_millis(120)
        {
            self.search_dirty = false;
            self.last_search_at = Instant::now();
            let prev_sb = self.term_parser.screen().scrollback();
            let prev_filter_scroll = self.filter_scroll;
            let prev_filter_len = self.filter_lines.len();
            self.recompute_search();
            if self.search_filter && prev_filter_scroll > 0 {
                let added = self.filter_lines.len().saturating_sub(prev_filter_len);
                let rows = self.term_parser.screen().size().0.get() as usize;
                let max_scroll = self.filter_lines.len().saturating_sub(rows);
                self.filter_scroll = prev_filter_scroll.saturating_add(added).min(max_scroll);
            } else if prev_sb > 0 {
                self.term_parser.screen_mut().set_scrollback(prev_sb);
            }
            dirty = true;
        }

        if let Some(writer) = self.log_file.as_mut()
            && self.last_log_flush.elapsed() >= Duration::from_millis(250)
        {
            let _ = writer.flush();
            self.last_log_flush = Instant::now();
        }

        let busy = self.is_connecting()
            || self.zmodem.is_some()
            || self.xymodem.is_some()
            || self.next_reconnect_at.is_some();
        if busy && self.last_spinner_tick.elapsed() >= Duration::from_millis(100) {
            self.last_spinner_tick = Instant::now();
            self.spinner_idx = (self.spinner_idx + 1) % 8;
            dirty = true;
        }

        dirty
    }

    fn ensure_selected_visible(&mut self, visible_rows: usize) {
        let items =
            SettingItem::scroll_items_for(self.active_tab, self.is_network, self.net_cfg.protocol);
        let Some(pos) = items.iter().position(|&i| i == self.selected_item) else {
            return;
        };
        let visible = visible_rows.max(1);
        if pos < self.settings_scroll {
            self.settings_scroll = pos;
        } else if pos >= self.settings_scroll + visible {
            self.settings_scroll = pos + 1 - visible;
        }
    }

    fn move_selection(&mut self, delta: isize, visible_rows: usize) {
        let items =
            SettingItem::list_for(self.active_tab, self.is_network, self.net_cfg.protocol);
        if items.is_empty() {
            return;
        }
        let cur = items
            .iter()
            .position(|&i| i == self.selected_item)
            .unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(items.len() as isize) as usize;
        self.selected_item = items[next];
        self.ensure_selected_visible(visible_rows);
    }

    pub fn dropdown_options(&self, item: SettingItem) -> Vec<String> {
        let l = self.lang();
        match item {
            SettingItem::TransportMode => vec![
                l.t(Tr::Serial).to_string(),
                l.t(Tr::Network).to_string(),
            ],
            SettingItem::SerialPort => self
                .cached_ports
                .iter()
                .map(|p| p.display_name.clone())
                .collect(),
            SettingItem::BaudRate => {
                let mut opts: Vec<String> = BAUD_PRESETS.iter().map(|b| b.to_string()).collect();
                opts.push(l.t(Tr::Custom).to_string());
                opts
            }
            SettingItem::DataBits => DataBitsOption::ALL
                .iter()
                .map(|d| d.label().to_string())
                .collect(),
            SettingItem::Parity => ParityOption::ALL
                .iter()
                .map(|p| p.label().to_string())
                .collect(),
            SettingItem::StopBits => StopBitsOption::ALL
                .iter()
                .map(|s| s.label().to_string())
                .collect(),
            SettingItem::FlowControl => FlowControlOption::ALL
                .iter()
                .map(|f| f.label().to_string())
                .collect(),
            SettingItem::NetProtocol => ["SSH", "Telnet", "WS/WSS", "TCP", "UDP"]
                .into_iter()
                .map(String::from)
                .collect(),
            SettingItem::NetRole => [l.t(Tr::Client), l.t(Tr::Server)]
                .into_iter()
                .map(String::from)
                .collect(),
            SettingItem::NetIdleTimeout => {
                let sec = l.t(Tr::SecUnit);
                [
                    l.t(Tr::Off).to_string(),
                    format!("30{sec}"),
                    format!("60{sec}"),
                    format!("120{sec}"),
                    format!("300{sec}"),
                ]
                .to_vec()
            }
            SettingItem::Charset => CHARSET_PRESETS.iter().map(|s| (*s).to_string()).collect(),
            SettingItem::Newline => NewlineMode::ALL
                .iter()
                .map(|n| n.short_label().to_string())
                .collect(),
            SettingItem::FileTransfer => [
                l.t(Tr::ZmodemSend),
                l.t(Tr::ZmodemRecv),
                l.t(Tr::YmodemSend),
                l.t(Tr::YmodemRecv),
                l.t(Tr::XmodemSend),
                l.t(Tr::Xmodem1kSend),
                l.t(Tr::XmodemRecv),
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            SettingItem::Language => LanguageMode::ALL
                .iter()
                .map(|m| m.label(l).to_string())
                .collect(),
            _ => Vec::new(),
        }
    }

    fn open_dropdown(&mut self, item: SettingItem) {
        if self.dropdown.as_ref().is_some_and(|d| d.item == item) {
            self.dropdown = None;
            return;
        }
        if item == SettingItem::SerialPort {
            self.cached_ports = list_ports();
            self.last_port_scan = Instant::now();
        }
        let selected = match item {
            SettingItem::TransportMode => usize::from(self.is_network),
            SettingItem::SerialPort => self
                .cached_ports
                .iter()
                .position(|p| p.port_name.eq_ignore_ascii_case(&self.serial_cfg.port_name))
                .unwrap_or(0),
            SettingItem::BaudRate => BAUD_PRESETS
                .iter()
                .position(|&b| b == self.serial_cfg.baud_rate)
                .unwrap_or(BAUD_PRESETS.len()),
            SettingItem::DataBits => DataBitsOption::ALL
                .iter()
                .position(|&d| d == self.serial_cfg.data_bits)
                .unwrap_or(0),
            SettingItem::Parity => ParityOption::ALL
                .iter()
                .position(|&p| p == self.serial_cfg.parity)
                .unwrap_or(0),
            SettingItem::StopBits => StopBitsOption::ALL
                .iter()
                .position(|&s| s == self.serial_cfg.stop_bits)
                .unwrap_or(0),
            SettingItem::FlowControl => FlowControlOption::ALL
                .iter()
                .position(|&f| f == self.serial_cfg.flow_control)
                .unwrap_or(0),
            SettingItem::NetProtocol => match self.net_cfg.protocol {
                NetProtocol::Ssh => 0,
                NetProtocol::Telnet => 1,
                NetProtocol::WebSocket => 2,
                NetProtocol::TcpClient | NetProtocol::TcpServer => 3,
                NetProtocol::UdpClient | NetProtocol::UdpServer => 4,
            },
            SettingItem::NetRole => usize::from(matches!(
                self.net_cfg.protocol,
                NetProtocol::TcpServer | NetProtocol::UdpServer
            )),
            SettingItem::NetIdleTimeout => [0u64, 30, 60, 120, 300]
                .iter()
                .position(|&v| v == self.net_cfg.idle_timeout_secs)
                .unwrap_or(0),
            SettingItem::Charset => CHARSET_PRESETS
                .iter()
                .position(|c| c.eq_ignore_ascii_case(self.serial_cfg.out_charset.label()))
                .unwrap_or(0),
            SettingItem::Newline => NewlineMode::ALL
                .iter()
                .position(|&n| n == self.serial_cfg.newline)
                .unwrap_or(0),
            SettingItem::FileTransfer => 0,
            SettingItem::Language => LanguageMode::ALL
                .iter()
                .position(|&m| m == self.language_mode)
                .unwrap_or(0),
            _ => return,
        };
        self.dropdown = Some(DropdownState {
            item,
            selected,
            scroll: selected.saturating_sub(3),
        });
    }

    fn apply_dropdown_choice(&mut self, idx: usize) {
        let Some(item) = self.dropdown.take().map(|d| d.item) else {
            return;
        };
        let mut conn_changed = false;
        match item {
            SettingItem::TransportMode => {
                let next_net = idx == 1;
                if self.is_network != next_net {
                    self.is_network = next_net;
                    self.next_reconnect_at = None;
                    self.settings_scroll = 0;
                    conn_changed = true;
                }
            }
            SettingItem::SerialPort => {
                if idx < self.cached_ports.len() {
                    let next_port = self.cached_ports[idx].port_name.clone();
                    if self.serial_cfg.port_name != next_port {
                        self.serial_cfg.port_name = next_port;
                        conn_changed = true;
                    }
                }
            }
            SettingItem::BaudRate => {
                if idx < BAUD_PRESETS.len() {
                    if self.serial_cfg.baud_rate != BAUD_PRESETS[idx] {
                        self.serial_cfg.baud_rate = BAUD_PRESETS[idx];
                        conn_changed = true;
                    }
                } else {
                    self.start_inline_edit(
                        SettingItem::BaudRate,
                        self.serial_cfg.baud_rate.to_string(),
                    );
                }
            }
            SettingItem::DataBits => {
                if idx < DataBitsOption::ALL.len()
                    && self.serial_cfg.data_bits != DataBitsOption::ALL[idx]
                {
                    self.serial_cfg.data_bits = DataBitsOption::ALL[idx];
                    conn_changed = true;
                }
            }
            SettingItem::Parity => {
                if idx < ParityOption::ALL.len()
                    && self.serial_cfg.parity != ParityOption::ALL[idx]
                {
                    self.serial_cfg.parity = ParityOption::ALL[idx];
                    conn_changed = true;
                }
            }
            SettingItem::StopBits => {
                if idx < StopBitsOption::ALL.len()
                    && self.serial_cfg.stop_bits != StopBitsOption::ALL[idx]
                {
                    self.serial_cfg.stop_bits = StopBitsOption::ALL[idx];
                    conn_changed = true;
                }
            }
            SettingItem::FlowControl => {
                if idx < FlowControlOption::ALL.len()
                    && self.serial_cfg.flow_control != FlowControlOption::ALL[idx]
                {
                    self.serial_cfg.flow_control = FlowControlOption::ALL[idx];
                    conn_changed = true;
                }
            }
            SettingItem::NetProtocol => {
                let is_server = matches!(
                    self.net_cfg.protocol,
                    NetProtocol::TcpServer | NetProtocol::UdpServer
                );
                let new_proto = match idx {
                    0 => Some(NetProtocol::Ssh),
                    1 => Some(NetProtocol::Telnet),
                    2 => Some(NetProtocol::WebSocket),
                    3 => Some(if is_server {
                        NetProtocol::TcpServer
                    } else {
                        NetProtocol::TcpClient
                    }),
                    4 => Some(if is_server {
                        NetProtocol::UdpServer
                    } else {
                        NetProtocol::UdpClient
                    }),
                    _ => None,
                };
                if let Some(new_proto) = new_proto
                    && self.net_cfg.protocol != new_proto
                {
                    let old_default = self.net_cfg.protocol.default_port();
                    self.net_cfg.protocol = new_proto;
                    self.next_reconnect_at = None;
                    if self.net_cfg.port == old_default {
                        self.net_cfg.port = new_proto.default_port();
                    }
                    conn_changed = true;
                }
            }
            SettingItem::NetRole => {
                self.next_reconnect_at = None;
                let next_proto = match (self.net_cfg.protocol, idx) {
                    (NetProtocol::TcpClient | NetProtocol::TcpServer, 1) => NetProtocol::TcpServer,
                    (NetProtocol::TcpClient | NetProtocol::TcpServer, _) => NetProtocol::TcpClient,
                    (NetProtocol::UdpClient | NetProtocol::UdpServer, 1) => NetProtocol::UdpServer,
                    (NetProtocol::UdpClient | NetProtocol::UdpServer, _) => NetProtocol::UdpClient,
                    (other, _) => other,
                };
                if self.net_cfg.protocol != next_proto {
                    self.net_cfg.protocol = next_proto;
                    conn_changed = true;
                }
            }
            SettingItem::NetIdleTimeout => {
                const VALS: &[u64] = &[0, 30, 60, 120, 300];
                if idx < VALS.len() && self.net_cfg.idle_timeout_secs != VALS[idx] {
                    self.net_cfg.idle_timeout_secs = VALS[idx];
                    conn_changed = true;
                }
            }
            SettingItem::Charset => {
                if idx < CHARSET_PRESETS.len()
                    && let Ok(spec) = CharsetSpec::parse(CHARSET_PRESETS[idx])
                {
                    self.serial_cfg.in_charset = spec.clone();
                    self.serial_cfg.out_charset = spec.clone();
                    self.formatter.set_out_charset(spec.new_decoder());
                }
            }
            SettingItem::Newline => {
                if idx < NewlineMode::ALL.len() {
                    self.serial_cfg.newline = NewlineMode::ALL[idx];
                }
            }
            SettingItem::FileTransfer => {
                let l = self.lang();
                if !self.is_connected() {
                    self.last_notice = l.t(Tr::Disconnected).to_string();
                } else if self.zmodem.is_some() || self.xymodem.is_some() {
                    self.last_notice = l.t(Tr::TransferInProgress).to_string();
                } else if self.pending_dialog.is_some() {
                    self.last_notice = l.t(Tr::DialogAlreadyOpen).to_string();
                } else {
                    let cwd = std::env::current_dir()
                        .unwrap_or_else(|_| std::path::PathBuf::from("."));
                    let (tx, rx) = mpsc::channel();
                    let parent = crate::dialog::ParentWindow::capture();
                    let kind = match idx {
                        0 | 2 | 4..=5 => {
                            let pending = match idx {
                                0 => PendingDialog::SendZmodem,
                                2 => PendingDialog::SendXy(XyProtocol::Ymodem),
                                4 => PendingDialog::SendXy(XyProtocol::Xmodem),
                                _ => PendingDialog::SendXy(XyProtocol::Xmodem1k),
                            };
                            thread::spawn(move || {
                                let _ = tx.send(
                                    parent.with_dialog(|d| d.set_directory(&cwd).pick_file()),
                                );
                            });
                            Some(pending)
                        }
                        1 | 3 | 6 => {
                            let (prefix, pending) = match idx {
                                1 => ("zmodem", PendingDialog::RecvZmodem),
                                3 => ("ymodem", PendingDialog::RecvXy(XyProtocol::Ymodem)),
                                _ => ("xmodem", PendingDialog::RecvXy(XyProtocol::Xmodem)),
                            };
                            let name =
                                format!("{prefix}_{}.bin", Local::now().format("%Y%m%d_%H%M%S"));
                            thread::spawn(move || {
                                let _ = tx.send(parent.with_dialog(|d| {
                                    d.set_file_name(&name).set_directory(&cwd).save_file()
                                }));
                            });
                            Some(pending)
                        }
                        _ => None,
                    };
                    if let Some(k) = kind {
                        self.pending_dialog = Some((k, rx));
                        self.last_notice = l.t(Tr::SelectFilePrompt).to_string();
                    }
                }
            }
            SettingItem::Language => {
                if idx < LanguageMode::ALL.len() {
                    self.language_mode = LanguageMode::ALL[idx];
                }
            }
            _ => {}
        }
        if conn_changed
            && (item == SettingItem::TransportMode
                || self.is_current_mode_connected()
                || self.is_connecting())
        {
            self.reconnect_if_active();
        }
        self.title_dirty = true;
        self.save_config();
    }

    fn activate_setting(&mut self, item: SettingItem) {
        match item {
            SettingItem::TransportMode => {
                self.open_dropdown(SettingItem::TransportMode);
            }
            SettingItem::ConnectToggle => self.toggle_connection(),
            SettingItem::ShowInputBox => {
                self.show_input_box = !self.show_input_box;
                if !self.show_input_box {
                    self.search_open = false;
                    self.clear_search_results();
                }
            }
            SettingItem::SerialPort => {
                self.open_dropdown(SettingItem::SerialPort);
            }
            SettingItem::BaudRate => {
                self.open_dropdown(SettingItem::BaudRate);
            }
            SettingItem::DataBits => {
                self.open_dropdown(SettingItem::DataBits);
            }
            SettingItem::Parity => {
                self.open_dropdown(SettingItem::Parity);
            }
            SettingItem::StopBits => {
                self.open_dropdown(SettingItem::StopBits);
            }
            SettingItem::FlowControl => {
                self.open_dropdown(SettingItem::FlowControl);
            }
            SettingItem::NetProtocol => {
                self.open_dropdown(SettingItem::NetProtocol);
            }
            SettingItem::NetRole => {
                self.open_dropdown(SettingItem::NetRole);
            }
            SettingItem::NetHost => {
                self.editing_item = Some(SettingItem::NetHost);
                self.edit_buf = self.net_cfg.host.clone();
            }
            SettingItem::NetPort => {
                self.editing_item = Some(SettingItem::NetPort);
                self.edit_buf = self.net_cfg.port.to_string();
            }
            SettingItem::NetLocalPort => {
                self.editing_item = Some(SettingItem::NetLocalPort);
                self.edit_buf = if self.net_cfg.local_port == 0 {
                    String::new()
                } else {
                    self.net_cfg.local_port.to_string()
                };
            }
            SettingItem::AutoReconnect => {
                self.auto_reconnect = !self.auto_reconnect;
                if !self.auto_reconnect {
                    self.next_reconnect_at = None;
                }
            }
            SettingItem::NetBroadcast => {
                self.net_cfg.udp_broadcast = !self.net_cfg.udp_broadcast;
                if self.is_current_mode_connected() || self.is_connecting() {
                    self.reconnect_if_active();
                }
            }
            SettingItem::NetMulticast => {
                self.editing_item = Some(SettingItem::NetMulticast);
                self.edit_buf = self.net_cfg.multicast_addr.clone();
            }
            SettingItem::NetIdleTimeout => {
                self.open_dropdown(SettingItem::NetIdleTimeout);
            }
            SettingItem::SshUser => {
                self.editing_item = Some(SettingItem::SshUser);
                self.edit_buf = self.net_cfg.ssh_user.clone();
            }
            SettingItem::SshPassword => {
                self.editing_item = Some(SettingItem::SshPassword);
                self.edit_buf = self.net_cfg.ssh_password.clone();
            }
            SettingItem::SshKeyPath => {
                if self.pending_dialog.is_some() {
                    self.last_notice = "已有文件对话框打开中".to_string();
                    return;
                }
                let init_dir = if !self.net_cfg.ssh_key_path.is_empty()
                    && let Some(parent_dir) = std::path::Path::new(&self.net_cfg.ssh_key_path).parent()
                    && parent_dir.is_dir()
                {
                    parent_dir.to_path_buf()
                } else if let Some(ssh_dir) = std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .map(|h| std::path::PathBuf::from(h).join(".ssh"))
                    .filter(|p| p.is_dir())
                {
                    ssh_dir
                } else {
                    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
                };
                let (tx, rx) = mpsc::channel();
                let parent = crate::dialog::ParentWindow::capture();
                thread::spawn(move || {
                    let chosen = parent.with_dialog(|d| {
                        d.set_directory(&init_dir)
                            .add_filter("所有文件", &["*"])
                            .add_filter("SSH 私钥", &["pem", "key", "ppk"])
                            .pick_file()
                    });
                    let _ = tx.send(chosen);
                });
                self.pending_dialog = Some((PendingDialog::SshKey, rx));
                self.last_notice = "请选择私钥文件...".to_string();
            }
            SettingItem::Charset => {
                self.open_dropdown(SettingItem::Charset);
            }
            SettingItem::Newline => {
                self.open_dropdown(SettingItem::Newline);
            }
            SettingItem::Timestamp => {
                self.timestamp = !self.timestamp;
                self.formatter.timestamp = self.timestamp;
            }
            SettingItem::Echo => {
                self.serial_cfg.echo_mode = !self.serial_cfg.echo_mode;
            }
            SettingItem::SaveToFile => {
                if self.log_file.is_some() {
                    self.log_file = None;
                    self.last_notice = "已停止保存到文件".to_string();
                } else if self.pending_dialog.is_some() {
                    self.last_notice = "已有文件对话框打开中".to_string();
                } else {
                    let default_name =
                        format!("{}.log", Local::now().format("%Y%m%d_%H%M%S"));
                    let cwd = std::env::current_dir()
                        .unwrap_or_else(|_| std::path::PathBuf::from("."));
                    let (tx, rx) = mpsc::channel();
                    let parent = crate::dialog::ParentWindow::capture();
                    thread::spawn(move || {
                        let chosen = parent.with_dialog(|d| {
                            d.set_file_name(&default_name)
                                .set_directory(&cwd)
                                .add_filter("日志文件", &["log", "txt"])
                                .add_filter("所有文件", &["*"])
                                .save_file()
                        });
                        let _ = tx.send(chosen);
                    });
                    self.pending_dialog = Some((PendingDialog::SaveLog, rx));
                    self.last_notice = "请选择保存路径...".to_string();
                }
            }
            SettingItem::RepeatSend => {
                self.editing_item = Some(SettingItem::RepeatSend);
                self.edit_buf = if self.repeat_send {
                    self.repeat_interval_ms.to_string()
                } else {
                    String::new()
                };
            }
            SettingItem::FileTransfer => {
                if !self.is_connected() {
                    self.last_notice = self.lang().t(Tr::Disconnected).to_string();
                    self.title_dirty = true;
                } else {
                    self.open_dropdown(SettingItem::FileTransfer);
                }
            }
            SettingItem::IntegrateWindowsTerminal => {
                self.run_integration(
                    crate::integration::IntegrationTarget::WindowsTerminal,
                    !self.wt_integrated,
                );
            }
            SettingItem::IntegrateVsCode => {
                self.run_integration(
                    crate::integration::IntegrationTarget::VsCode,
                    !self.vscode_integrated,
                );
            }
            SettingItem::CheckUpdate => {
                self.trigger_update_action();
            }
            SettingItem::Language => {
                self.open_dropdown(SettingItem::Language);
            }
            SettingItem::ScrollbackLines => {
                self.editing_item = Some(SettingItem::ScrollbackLines);
                self.edit_buf = if self.scrollback_lines == 0 {
                    String::new()
                } else {
                    self.scrollback_lines.to_string()
                };
            }
        }
        if self.editing_item.is_some() {
            self.edit_cursor = self.edit_buf.len();
        }
        self.title_dirty = true;
        self.save_config();
    }

    fn start_inline_edit(&mut self, item: SettingItem, buf: String) {
        self.edit_cursor = buf.len();
        self.edit_buf = buf;
        self.editing_item = Some(item);
    }

    fn commit_inline_edit(&mut self) {
        static RE_BAUD: OnceLock<Regex> = OnceLock::new();
        static RE_HOST: OnceLock<Regex> = OnceLock::new();
        static RE_PORT: OnceLock<Regex> = OnceLock::new();
        static RE_LOCAL_PORT: OnceLock<Regex> = OnceLock::new();
        static RE_MULTICAST: OnceLock<Regex> = OnceLock::new();
        static RE_REPEAT: OnceLock<Regex> = OnceLock::new();

        let Some(item) = self.editing_item.take() else {
            return;
        };
        let val = self.edit_buf.trim().to_string();
        let mut conn_changed = false;
        match item {
            SettingItem::BaudRate => {
                let re = RE_BAUD.get_or_init(|| Regex::new(r"^[1-9]\d*$").expect("valid regex"));
                if re.is_match(&val)
                    && let Ok(b) = val.parse::<u32>()
                {
                    if self.serial_cfg.baud_rate != b {
                        self.serial_cfg.baud_rate = b;
                        conn_changed = true;
                    }
                } else {
                    self.last_notice = "无效波特率".to_string();
                }
            }
            SettingItem::NetHost => {
                let re = RE_HOST.get_or_init(|| {
                    Regex::new(
                        r"^(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)(?:\.(?:25[0-5]|2[0-4]\d|1?\d?\d)){3}|[A-Za-z0-9](?:[A-Za-z0-9\-]{0,61}[A-Za-z0-9])?(?:\.[A-Za-z0-9](?:[A-Za-z0-9\-]{0,61}[A-Za-z0-9])?)*|\[?[0-9A-Fa-f:]+\]?)$",
                    )
                    .expect("valid regex")
                });
                let is_ws_url = self.net_cfg.protocol == NetProtocol::WebSocket
                    && (val.starts_with("ws://") || val.starts_with("wss://"))
                    && val.len() > 5;
                if is_ws_url || re.is_match(&val) {
                    if self.net_cfg.host != val {
                        self.net_cfg.host = val;
                        conn_changed = true;
                    }
                } else {
                    self.last_notice = "请输入有效的IP、主机名或WS地址".to_string();
                }
            }
            SettingItem::NetPort => {
                let re = RE_PORT.get_or_init(|| {
                    Regex::new(r"^(?:[1-9]\d{0,3}|[1-5]\d{4}|6(?:[0-4]\d{3}|5(?:[0-4]\d{2}|5(?:[0-2]\d|3[0-5]))))$")
                        .expect("valid regex")
                });
                if re.is_match(&val)
                    && let Ok(port) = val.parse::<u16>()
                {
                    if self.net_cfg.port != port {
                        self.net_cfg.port = port;
                        conn_changed = true;
                    }
                } else {
                    self.last_notice = "端口应为 1..65535".to_string();
                }
            }
            SettingItem::NetLocalPort => {
                let re = RE_LOCAL_PORT.get_or_init(|| {
                    Regex::new(r"^(?:|0|[1-9]\d{0,3}|[1-5]\d{4}|6(?:[0-4]\d{3}|5(?:[0-4]\d{2}|5(?:[0-2]\d|3[0-5]))))$")
                        .expect("valid regex")
                });
                if !re.is_match(&val) {
                    self.last_notice = "本地端口应为 0..65535".to_string();
                } else if val.is_empty() || val == "0" {
                    if self.net_cfg.local_port != 0 {
                        self.net_cfg.local_port = 0;
                        conn_changed = true;
                    }
                } else if let Ok(port) = val.parse::<u16>() {
                    if self.net_cfg.local_port != port {
                        self.net_cfg.local_port = port;
                        conn_changed = true;
                    }
                }
            }
            SettingItem::NetMulticast => {
                let re = RE_MULTICAST.get_or_init(|| {
                    Regex::new(
                        r"^(?:|(?:22[4-9]|23\d)(?:\.(?:25[0-5]|2[0-4]\d|1?\d?\d)){3})$",
                    )
                    .expect("valid regex")
                });
                if !re.is_match(&val) {
                    self.last_notice = "请输入有效组播IP(224.0.0.0~239.255.255.255)".to_string();
                } else if val.is_empty() {
                    if !self.net_cfg.multicast_addr.is_empty() {
                        self.net_cfg.multicast_addr.clear();
                        conn_changed = true;
                    }
                } else if self.net_cfg.multicast_addr != val {
                    self.net_cfg.multicast_addr = val;
                    conn_changed = true;
                }
            }
            SettingItem::SshUser => {
                let next_user = if val.is_empty() {
                    "root".to_string()
                } else {
                    val
                };
                if self.net_cfg.ssh_user != next_user {
                    self.net_cfg.ssh_user = next_user;
                    conn_changed = true;
                }
            }
            SettingItem::SshPassword => {
                if self.net_cfg.ssh_password != val {
                    self.net_cfg.ssh_password = val;
                    conn_changed = true;
                }
            }
            SettingItem::SshKeyPath => {
                if self.net_cfg.ssh_key_path != val {
                    self.net_cfg.ssh_key_path = val;
                    conn_changed = true;
                }
            }
            SettingItem::RepeatSend => {
                let re = RE_REPEAT
                    .get_or_init(|| Regex::new(r"^(?:|0|[1-9]\d+)$").expect("valid regex"));
                if !re.is_match(&val) {
                    self.last_notice = "循环周期至少 10ms（留空关闭）".to_string();
                } else if val.is_empty() || val == "0" {
                    self.repeat_send = false;
                    self.next_repeat_at = None;
                } else if let Ok(ms) = val.parse::<u64>() {
                    if !(10..=86_400_000).contains(&ms) {
                        self.last_notice = "循环周期范围 10~86400000 ms（留空关闭）".to_string();
                    } else {
                        self.repeat_send = true;
                        self.repeat_interval_ms = ms;
                        if self.transport.is_some() {
                            self.next_repeat_at =
                                Instant::now().checked_add(Duration::from_millis(ms));
                        }
                    }
                } else {
                    self.last_notice = "循环周期数值过大".to_string();
                }
            }
            SettingItem::ScrollbackLines => {
                static RE_SB: OnceLock<Regex> = OnceLock::new();
                let re = RE_SB.get_or_init(|| Regex::new(r"^\d*$").expect("valid regex"));
                if !re.is_match(&val) {
                    self.last_notice = "请输入有效行数（0或留空为无限）".to_string();
                } else {
                    let next_lines = if val.is_empty() {
                        0
                    } else if let Ok(n) = val.parse::<usize>() {
                        n
                    } else {
                        self.last_notice = "行数数值过大".to_string();
                        self.edit_buf.clear();
                        return;
                    };
                    if next_lines != self.scrollback_lines {
                        self.scrollback_lines = next_lines;
                        let (rows, cols) = self.term_parser.screen().size();
                        let saved = self.term_parser.screen().state_formatted();
                        let effective = if next_lines == 0 {
                            usize::MAX
                        } else {
                            next_lines
                        };
                        let mut new_parser = vt100::Parser::new(rows, cols, effective);
                        new_parser.process(saved.as_bytes());
                        self.term_parser = new_parser;
                        self.term_sel = None;
                        if self.search_open {
                            self.recompute_search();
                        }
                    }
                }
            }
            _ => {}
        }
        if conn_changed && (self.is_current_mode_connected() || self.is_connecting()) {
            self.reconnect_if_active();
        }
        self.edit_buf.clear();
        self.edit_cursor = 0;
        self.title_dirty = true;
        self.save_config();
    }

    fn handle_key(&mut self, key: KeyEvent, visible_rows: usize, dd_visible_rows: usize) {
        if key.code == KeyCode::F(10)
            || (key.code == KeyCode::Char('q') && key.modifiers.contains(KeyModifiers::CONTROL))
        {
            self.should_quit = true;
            return;
        }

        if self.zmodem.is_some() || self.xymodem.is_some() {
            if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
            {
                self.cancel_transfer();
            }
            return;
        }

        if !self.is_collapsed()
            && self.editing_item.is_none()
            && let Some(dd_item) = self.dropdown.as_ref().map(|d| d.item)
        {
            let count = self.dropdown_options(dd_item).len();
            let vis = dd_visible_rows.max(1);
            match key.code {
                KeyCode::Esc => {
                    self.dropdown = None;
                }
                KeyCode::Up => {
                    if count > 0
                        && let Some(dd) = self.dropdown.as_mut()
                    {
                        dd.selected = if dd.selected == 0 {
                            count - 1
                        } else {
                            dd.selected - 1
                        };
                        if dd.selected < dd.scroll {
                            dd.scroll = dd.selected;
                        } else if dd.selected >= dd.scroll + vis {
                            dd.scroll = dd.selected + 1 - vis;
                        }
                    }
                }
                KeyCode::Down => {
                    if count > 0
                        && let Some(dd) = self.dropdown.as_mut()
                    {
                        dd.selected = (dd.selected + 1) % count;
                        if dd.selected < dd.scroll {
                            dd.scroll = dd.selected;
                        } else if dd.selected >= dd.scroll + vis {
                            dd.scroll = dd.selected + 1 - vis;
                        }
                    }
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    if let Some(idx) = self.dropdown.as_ref().map(|d| d.selected) {
                        self.apply_dropdown_choice(idx);
                    }
                }
                _ => {}
            }
            return;
        }

        if !self.is_collapsed() && !self.focus_terminal && self.in_settings && !self.focus_input_in_split {
            if let Some(editing) = self.editing_item {
                let mut cur = self.edit_cursor.min(self.edit_buf.len());
                match key.code {
                    KeyCode::Enter => self.commit_inline_edit(),
                    KeyCode::Esc => {
                        self.editing_item = None;
                        self.edit_buf.clear();
                        self.edit_cursor = 0;
                    }
                    KeyCode::Left
                        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                    {
                        self.edit_cursor = Self::prev_word_boundary(&self.edit_buf, cur);
                    }
                    KeyCode::Right
                        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                    {
                        self.edit_cursor = Self::next_word_boundary(&self.edit_buf, cur);
                    }
                    KeyCode::Left | KeyCode::Char('b')
                        if key.code == KeyCode::Left
                            || key.modifiers.contains(KeyModifiers::CONTROL) =>
                    {
                        self.edit_cursor = ui::prev_grapheme_boundary(&self.edit_buf, cur);
                    }
                    KeyCode::Right | KeyCode::Char('f')
                        if key.code == KeyCode::Right
                            || key.modifiers.contains(KeyModifiers::CONTROL) =>
                    {
                        self.edit_cursor = ui::next_grapheme_boundary(&self.edit_buf, cur);
                    }
                    KeyCode::Home | KeyCode::Char('a')
                        if key.code == KeyCode::Home
                            || key.modifiers.contains(KeyModifiers::CONTROL) =>
                    {
                        self.edit_cursor = 0;
                    }
                    KeyCode::End | KeyCode::Char('e')
                        if key.code == KeyCode::End
                            || key.modifiers.contains(KeyModifiers::CONTROL) =>
                    {
                        self.edit_cursor = self.edit_buf.len();
                    }
                    KeyCode::Backspace
                        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                    {
                        let prev = Self::prev_word_boundary(&self.edit_buf, cur);
                        if prev < cur {
                            self.edit_buf.drain(prev..cur);
                            self.edit_cursor = prev;
                        }
                    }
                    KeyCode::Char('w') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        let prev = Self::prev_word_boundary(&self.edit_buf, cur);
                        if prev < cur {
                            self.edit_buf.drain(prev..cur);
                            self.edit_cursor = prev;
                        }
                    }
                    KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        if cur > 0 {
                            self.edit_buf.drain(..cur);
                            self.edit_cursor = 0;
                        }
                    }
                    KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        if cur < self.edit_buf.len() {
                            self.edit_buf.truncate(cur);
                        }
                    }
                    KeyCode::Backspace | KeyCode::Char('h')
                        if key.code == KeyCode::Backspace
                            || key.modifiers.contains(KeyModifiers::CONTROL) =>
                    {
                        let prev = ui::prev_grapheme_boundary(&self.edit_buf, cur);
                        if prev < cur {
                            self.edit_buf.drain(prev..cur);
                            self.edit_cursor = prev;
                        }
                    }
                    KeyCode::Delete | KeyCode::Char('d')
                        if key.code == KeyCode::Delete
                            || key.modifiers.contains(KeyModifiers::CONTROL) =>
                    {
                        let next = ui::next_grapheme_boundary(&self.edit_buf, cur);
                        if next > cur {
                            self.edit_buf.drain(cur..next);
                        }
                    }
                    KeyCode::Char(c)
                        if !key.modifiers.contains(KeyModifiers::CONTROL)
                            && !key.modifiers.contains(KeyModifiers::ALT) =>
                    {
                        let mut candidate = self.edit_buf.clone();
                        cur = cur.min(candidate.len());
                        candidate.insert(cur, c);
                        if inline_input_allows(editing, &candidate) {
                            self.edit_buf.insert(cur, c);
                            self.edit_cursor = cur + c.len_utf8();
                        }
                    }
                    _ => {}
                }
                return;
            }

            match key.code {
                KeyCode::Up | KeyCode::BackTab => self.move_selection(-1, visible_rows),
                KeyCode::Down | KeyCode::Tab => self.move_selection(1, visible_rows),
                KeyCode::Left | KeyCode::Right | KeyCode::Enter | KeyCode::Char(' ') => {
                    self.activate_setting(self.selected_item);
                }
                KeyCode::Char('e') => {
                    let can_edit_conn = matches!(
                            self.selected_item,
                            SettingItem::BaudRate
                                | SettingItem::NetHost
                                | SettingItem::NetPort
                                | SettingItem::NetLocalPort
                                | SettingItem::NetMulticast
                                | SettingItem::SshUser
                                | SettingItem::SshPassword
                                | SettingItem::SshKeyPath
                        );
                    if can_edit_conn
                        || self.selected_item == SettingItem::RepeatSend
                        || self.selected_item == SettingItem::ScrollbackLines
                    {
                        self.edit_buf = match self.selected_item {
                            SettingItem::BaudRate => self.serial_cfg.baud_rate.to_string(),
                            SettingItem::RepeatSend => {
                                if self.repeat_send {
                                    self.repeat_interval_ms.to_string()
                                } else {
                                    String::new()
                                }
                            }
                            SettingItem::ScrollbackLines => {
                                if self.scrollback_lines == 0 {
                                    String::new()
                                } else {
                                    self.scrollback_lines.to_string()
                                }
                            }
                            SettingItem::NetHost => self.net_cfg.host.clone(),
                            SettingItem::NetPort => self.net_cfg.port.to_string(),
                            SettingItem::NetLocalPort => {
                                if self.net_cfg.local_port == 0 {
                                    String::new()
                                } else {
                                    self.net_cfg.local_port.to_string()
                                }
                            }
                            SettingItem::NetMulticast => self.net_cfg.multicast_addr.clone(),
                            SettingItem::SshUser => self.net_cfg.ssh_user.clone(),
                            SettingItem::SshPassword => self.net_cfg.ssh_password.clone(),
                            SettingItem::SshKeyPath => self.net_cfg.ssh_key_path.clone(),
                            _ => String::new(),
                        };
                        self.edit_cursor = self.edit_buf.len();
                        self.editing_item = Some(self.selected_item);
                    }
                }
                _ => {}
            }
            return;
        }

        // Pre-input box mode (collapsed or focused right pane)
        if !self.is_collapsed()
            && !self.focus_terminal
            && self.show_input_box
            && (!self.in_settings || self.focus_input_in_split)
        {
            match key.code {
                KeyCode::Up
                | KeyCode::Char('p')
                    if key.code == KeyCode::Up || key.modifiers.contains(KeyModifiers::CONTROL) =>
                {
                    let shift = key.code == KeyCode::Up && key.modifiers.contains(KeyModifiers::SHIFT);
                    if !self.pre_input_move_vertical(-1, shift)
                        && !shift
                        && !self.pre_input_history.is_empty()
                    {
                        let idx = match self.pre_history_idx {
                            Some(i) => i.saturating_sub(1),
                            None => self.pre_input_history.len() - 1,
                        };
                        self.pre_history_idx = Some(idx);
                        self.pre_input_buf = self.pre_input_history[idx].clone();
                        self.pre_input_cursor = self.pre_input_buf.len();
                        self.pre_input_sel_anchor = None;
                        self.input_follow_bottom = true;
                        if self.search_open {
                            self.recompute_search();
                        }
                    }
                }
                KeyCode::Down
                | KeyCode::Char('n')
                    if key.code == KeyCode::Down || key.modifiers.contains(KeyModifiers::CONTROL) =>
                {
                    let shift =
                        key.code == KeyCode::Down && key.modifiers.contains(KeyModifiers::SHIFT);
                    if !self.pre_input_move_vertical(1, shift)
                        && !shift
                        && let Some(i) = self.pre_history_idx
                    {
                        if i + 1 < self.pre_input_history.len() {
                            self.pre_history_idx = Some(i + 1);
                            self.pre_input_buf = self.pre_input_history[i + 1].clone();
                        } else {
                            self.pre_history_idx = None;
                            self.pre_input_buf.clear();
                        }
                        self.pre_input_cursor = self.pre_input_buf.len();
                        self.pre_input_sel_anchor = None;
                        self.input_follow_bottom = true;
                        if self.search_open {
                            self.recompute_search();
                        }
                    }
                }
                KeyCode::Left
                    if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
                    let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
                    let new_idx = Self::prev_word_boundary(&self.pre_input_buf, cur);
                    self.pre_input_move_cursor(new_idx, shift);
                }
                KeyCode::Char('b') if key.modifiers.contains(KeyModifiers::ALT) => {
                    let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
                    let new_idx = Self::prev_word_boundary(&self.pre_input_buf, cur);
                    self.pre_input_move_cursor(new_idx, false);
                }
                KeyCode::Right
                    if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
                    let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
                    let new_idx = Self::next_word_boundary(&self.pre_input_buf, cur);
                    self.pre_input_move_cursor(new_idx, shift);
                }
                KeyCode::Char('f') if key.modifiers.contains(KeyModifiers::ALT) && !self.search_open => {
                    let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
                    let new_idx = Self::next_word_boundary(&self.pre_input_buf, cur);
                    self.pre_input_move_cursor(new_idx, false);
                }
                KeyCode::Left => {
                    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
                    let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
                    if !shift && let Some((s, _)) = self.pre_input_selection() {
                        self.pre_input_move_cursor(s, false);
                    } else if cur > 0 {
                        let prev = ui::prev_grapheme_boundary(&self.pre_input_buf, cur);
                        self.pre_input_move_cursor(prev, shift);
                    } else if !shift {
                        self.pre_input_sel_anchor = None;
                    }
                }
                KeyCode::Char('b') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
                    if cur > 0 {
                        let prev = ui::prev_grapheme_boundary(&self.pre_input_buf, cur);
                        self.pre_input_move_cursor(prev, false);
                    } else {
                        self.pre_input_sel_anchor = None;
                    }
                }
                KeyCode::Right => {
                    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
                    let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
                    if !shift && let Some((_, e)) = self.pre_input_selection() {
                        self.pre_input_move_cursor(e, false);
                    } else if cur < self.pre_input_buf.len() {
                        let next = ui::next_grapheme_boundary(&self.pre_input_buf, cur);
                        self.pre_input_move_cursor(next, shift);
                    } else if !shift {
                        self.pre_input_sel_anchor = None;
                    }
                }
                KeyCode::Char('f') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
                    if cur < self.pre_input_buf.len() {
                        let next = ui::next_grapheme_boundary(&self.pre_input_buf, cur);
                        self.pre_input_move_cursor(next, false);
                    } else {
                        self.pre_input_sel_anchor = None;
                    }
                }
                KeyCode::Home => {
                    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
                    let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
                    let line_start = self.pre_input_buf[..cur]
                        .rfind('\n')
                        .map_or(0, |p| p + 1);
                    self.pre_input_move_cursor(line_start, shift);
                }
                KeyCode::Char('a') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
                    let line_start = self.pre_input_buf[..cur]
                        .rfind('\n')
                        .map_or(0, |p| p + 1);
                    self.pre_input_move_cursor(line_start, false);
                }
                KeyCode::End => {
                    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
                    let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
                    let line_end = self.pre_input_buf[cur..]
                        .find('\n')
                        .map_or(self.pre_input_buf.len(), |p| cur + p);
                    self.pre_input_move_cursor(line_end, shift);
                }
                KeyCode::Char('e') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    let cur = self.pre_input_cursor.min(self.pre_input_buf.len());
                    let line_end = self.pre_input_buf[cur..]
                        .find('\n')
                        .map_or(self.pre_input_buf.len(), |p| cur + p);
                    self.pre_input_move_cursor(line_end, false);
                }
                KeyCode::Backspace
                    if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    self.pre_input_delete_prev_word();
                }
                KeyCode::Backspace => self.pre_input_backspace(),
                KeyCode::Char('h')
                    if key.modifiers.contains(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    self.pre_input_delete_prev_word();
                }
                KeyCode::Char('h') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.pre_input_backspace();
                }
                KeyCode::Delete
                    if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    self.pre_input_delete_next_word();
                }
                KeyCode::Delete => self.pre_input_delete(),
                KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::ALT) => {
                    self.pre_input_delete_next_word();
                }
                KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.pre_input_delete();
                }
                KeyCode::Enter => self.pre_input_insert_str("\n"),
                KeyCode::Char(c)
                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && (c.eq_ignore_ascii_case(&'j') || c.eq_ignore_ascii_case(&'m')) =>
                {
                    self.pre_input_insert_str("\n");
                }
                KeyCode::Char(c)
                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && c.eq_ignore_ascii_case(&'w') =>
                {
                    self.pre_input_delete_prev_word();
                }
                KeyCode::Char(c)
                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && c.eq_ignore_ascii_case(&'u') =>
                {
                    self.pre_input_kill_line_start();
                }
                KeyCode::Char(c)
                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && c.eq_ignore_ascii_case(&'k') =>
                {
                    self.pre_input_kill_line_end();
                }
                KeyCode::Char(c)
                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && c.eq_ignore_ascii_case(&'y') =>
                {
                    self.pre_input_yank();
                }
                KeyCode::Char(c)
                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && c.eq_ignore_ascii_case(&'c') =>
                {
                    self.copy_pre_input_selection();
                }
                KeyCode::Char(c)
                    if key.modifiers.contains(KeyModifiers::ALT)
                        && c.eq_ignore_ascii_case(&'r')
                        && self.search_open =>
                {
                    self.search_regex = !self.search_regex;
                    self.recompute_search();
                }
                KeyCode::Char(c)
                    if key.modifiers.contains(KeyModifiers::ALT)
                        && c.eq_ignore_ascii_case(&'c')
                        && self.search_open =>
                {
                    self.search_case_sensitive = !self.search_case_sensitive;
                    self.recompute_search();
                }
                KeyCode::Char(c)
                    if key.modifiers.contains(KeyModifiers::ALT)
                        && c.eq_ignore_ascii_case(&'f')
                        && self.search_open =>
                {
                    self.search_filter = !self.search_filter;
                    self.recompute_search();
                }
                KeyCode::Char(c)
                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && c.eq_ignore_ascii_case(&'x') =>
                {
                    self.copy_pre_input_selection();
                    if self.pre_input_delete_selection() {
                        self.pre_history_idx = None;
                        self.input_follow_bottom = true;
                        if self.search_open {
                            self.recompute_search();
                        }
                    }
                }
                KeyCode::Char(c)
                    if key.modifiers == (KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    let mut buf = [0u8; 4];
                    self.pre_input_insert_str(c.encode_utf8(&mut buf));
                }
                KeyCode::Char(c)
                    if !key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::ALT) =>
                {
                    let now = Instant::now();
                    let is_burst = self
                        .last_input_char_at
                        .is_some_and(|t| now.duration_since(t) <= Duration::from_millis(12));
                    self.last_input_char_at = Some(now);
                    let mut buf = [0u8; 4];
                    let s = c.encode_utf8(&mut buf);
                    if is_burst && self.search_open {
                        self.pre_input_delete_selection();
                        let idx = self.pre_input_cursor.min(self.pre_input_buf.len());
                        self.pre_input_buf.insert_str(idx, s);
                        self.pre_input_cursor = idx + s.len();
                        self.pre_history_idx = None;
                        self.input_follow_bottom = true;
                        self.paste_burst_pending_search = true;
                    } else {
                        self.paste_burst_pending_search = false;
                        self.pre_input_insert_str(s);
                    }
                }
                _ => {}
            }
            return;
        }

        // Native terminal mode
        let ctrl_shift = key
            .modifiers
            .contains(KeyModifiers::CONTROL | KeyModifiers::SHIFT);
        if ctrl_shift {
            match key.code {
                KeyCode::Char(c) if c.eq_ignore_ascii_case(&'c') => {
                    if let Some(sel) = self.term_sel {
                        self.copy_selection(sel);
                    }
                    return;
                }
                KeyCode::Char(c) if c.eq_ignore_ascii_case(&'v') => {
                    self.paste_from_clipboard();
                    return;
                }
                KeyCode::Home => {
                    self.term_parser.screen_mut().set_scrollback(usize::MAX);
                    return;
                }
                KeyCode::End => {
                    self.term_parser.screen_mut().set_scrollback(0);
                    return;
                }
                _ => {}
            }
        }
        if key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Insert {
            if let Some(sel) = self.term_sel {
                self.copy_selection(sel);
            }
            return;
        }
        if key.modifiers == KeyModifiers::SHIFT && key.code == KeyCode::Insert {
            self.paste_from_clipboard();
            return;
        }
        if key.modifiers.contains(KeyModifiers::SHIFT) {
            match key.code {
                KeyCode::PageUp => {
                    let page = self.term_parser.screen().size().0.get().saturating_sub(1).max(1) as isize;
                    self.scroll_terminal_by(page);
                    return;
                }
                KeyCode::PageDown => {
                    let page = self.term_parser.screen().size().0.get().saturating_sub(1).max(1) as isize;
                    self.scroll_terminal_by(-page);
                    return;
                }
                _ => {}
            }
        }
        let app_cursor = self.term_parser.screen().application_cursor();
        let mods = key.modifiers;
        match key.code {
            KeyCode::Up => self.send_terminal_input(encode_csi_or_ss3(app_cursor, 'A', mods)),
            KeyCode::Down => self.send_terminal_input(encode_csi_or_ss3(app_cursor, 'B', mods)),
            KeyCode::Right => self.send_terminal_input(encode_csi_or_ss3(app_cursor, 'C', mods)),
            KeyCode::Left => self.send_terminal_input(encode_csi_or_ss3(app_cursor, 'D', mods)),
            KeyCode::Home => self.send_terminal_input(encode_csi_or_ss3(app_cursor, 'H', mods)),
            KeyCode::End => self.send_terminal_input(encode_csi_or_ss3(app_cursor, 'F', mods)),
            KeyCode::PageUp => self.send_terminal_input(encode_tilde_key(5, mods)),
            KeyCode::PageDown => self.send_terminal_input(encode_tilde_key(6, mods)),
            KeyCode::Insert => self.send_terminal_input(encode_tilde_key(2, mods)),
            KeyCode::Tab => self.send_terminal_input(b"\t".to_vec()),
            KeyCode::BackTab => self.send_terminal_input(b"\x1b[Z".to_vec()),
            KeyCode::Esc => self.send_terminal_input(vec![0x1B]),
            KeyCode::Backspace => self.send_terminal_input(encode_backspace(mods)),
            KeyCode::Delete => self.send_terminal_input(encode_tilde_key(3, mods)),
            KeyCode::F(n) => {
                let bytes = match n {
                    1 => Some(encode_csi_or_ss3(true, 'P', mods)),
                    2 => Some(encode_csi_or_ss3(true, 'Q', mods)),
                    3 => Some(encode_csi_or_ss3(true, 'R', mods)),
                    4 => Some(encode_csi_or_ss3(true, 'S', mods)),
                    5 => Some(encode_tilde_key(15, mods)),
                    6 => Some(encode_tilde_key(17, mods)),
                    7 => Some(encode_tilde_key(18, mods)),
                    8 => Some(encode_tilde_key(19, mods)),
                    9 => Some(encode_tilde_key(20, mods)),
                    10 => Some(encode_tilde_key(21, mods)),
                    11 => Some(encode_tilde_key(23, mods)),
                    12 => Some(encode_tilde_key(24, mods)),
                    _ => None,
                };
                if let Some(s) = bytes {
                    self.send_terminal_input(s);
                }
            }
            KeyCode::Enter => {
                let mut bytes = Vec::new();
                if mods.contains(KeyModifiers::ALT) {
                    bytes.push(0x1B);
                }
                bytes.extend_from_slice(self.serial_cfg.newline.bytes());
                self.send_terminal_input(bytes);
            }
            KeyCode::Char(c) if key.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(ctrl_byte) = encode_ctrl_char(c) {
                    if key.modifiers.contains(KeyModifiers::ALT) {
                        self.send_terminal_input(vec![0x1B, ctrl_byte]);
                    } else {
                        self.send_terminal_input(vec![ctrl_byte]);
                    }
                }
            }
            KeyCode::Char(c) if key.modifiers.contains(KeyModifiers::ALT) => {
                let mut buf = [0u8; 4];
                let s = c.encode_utf8(&mut buf);
                let mut bytes = vec![0x1B];
                bytes.extend_from_slice(&self.serial_cfg.in_charset.encode_str(s));
                self.send_terminal_input(bytes);
            }
            KeyCode::Char(c) => {
                let mut buf = [0u8; 4];
                let s = c.encode_utf8(&mut buf);
                let bytes = self.serial_cfg.in_charset.encode_str(s);
                self.send_terminal_input(bytes);
            }
            _ => {}
        }
    }

    fn handle_paste(&mut self, text: String) {
        if self.zmodem.is_some() || self.xymodem.is_some() {
            return;
        }
        if !self.is_collapsed() && !self.focus_terminal && self.in_settings && !self.focus_input_in_split {
            if let Some(editing) = self.editing_item {
                let clean: String = text.chars().filter(|&c| c != '\r' && c != '\n').collect();
                let cur = self.edit_cursor.min(self.edit_buf.len());
                let mut candidate = self.edit_buf.clone();
                candidate.insert_str(cur, &clean);
                if inline_input_allows(editing, &candidate) {
                    self.edit_buf.insert_str(cur, &clean);
                    self.edit_cursor = cur + clean.len();
                }
            }
            return;
        }
        if !self.is_collapsed()
            && !self.focus_terminal
            && self.show_input_box
            && (!self.in_settings || self.focus_input_in_split)
        {
            let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
            self.pre_input_insert_str(&normalized);
            return;
        }
        if let Some(path) = parse_dropped_file(&text)
            && self.is_connected()
        {
            self.start_zmodem_send(&path, true);
            return;
        }
        let normalized = text.replace("\r\n", "\n");
        let nl_bytes = self.serial_cfg.newline.bytes();
        let mut out = Vec::new();
        for (idx, part) in normalized.split('\n').enumerate() {
            if idx > 0 {
                out.extend_from_slice(nl_bytes);
            }
            if !part.is_empty() {
                out.extend_from_slice(&self.serial_cfg.in_charset.encode_str(part));
            }
        }
        if !out.is_empty() {
            self.snap_terminal_to_bottom();
            self.clear_term_selection();
            if self.term_parser.screen().bracketed_paste() {
                let mut wrapped = Vec::with_capacity(out.len() + 12);
                wrapped.extend_from_slice(b"\x1b[200~");
                wrapped.extend_from_slice(&out);
                wrapped.extend_from_slice(b"\x1b[201~");
                out = wrapped;
            }
            if out.len() > 512 && !self.is_network {
                for chunk in out.chunks(256) {
                    self.send_bytes(chunk.to_vec());
                }
            } else {
                self.send_bytes(out);
            }
        }
    }

    fn clear_screen(&mut self) {
        self.rx_bytes = 0;
        self.tx_bytes = 0;
        self.rx_rate_bps = 0;
        self.tx_rate_bps = 0;
        self.last_rate_rx = 0;
        self.last_rate_tx = 0;
        self.last_rate_tick = Instant::now();
        self.term_parser.process(b"\x1b[2J\x1b[3J\x1b[H");
        self.term_parser.screen_mut().set_scrollback(0);
        self.clear_term_selection();
        self.last_notice = "已清屏".to_string();
        self.title_dirty = true;
    }

    fn build_pre_input_bytes(&self, text: &str) -> Result<Vec<u8>, String> {
        let nl_bytes = self.serial_cfg.newline.bytes();
        let mut bytes = Vec::new();
        for (idx, part) in text.split('\n').enumerate() {
            if idx > 0 {
                bytes.extend_from_slice(nl_bytes);
            }
            if !part.is_empty() {
                bytes.extend_from_slice(&self.serial_cfg.in_charset.encode_str(part));
            }
        }
        bytes.extend_from_slice(nl_bytes);
        Ok(bytes)
    }

    fn send_pre_input(&mut self) {
        let text = if self.repeat_send {
            self.pre_input_buf.clone()
        } else {
            self.pre_input_cursor = 0;
            self.pre_input_sel_anchor = None;
            let t = std::mem::take(&mut self.pre_input_buf);
            self.input_scroll = 0;
            self.input_follow_bottom = true;
            t
        };
        self.pre_history_idx = None;
        if !text.is_empty() && self.pre_input_history.last() != Some(&text) {
            self.pre_input_history.push(text.clone());
            if self.pre_input_history.len() > 50 {
                self.pre_input_history.remove(0);
            }
        }
        match self.build_pre_input_bytes(&text) {
            Ok(bytes) if !bytes.is_empty() => {
                self.send_terminal_input(bytes);
                if self.repeat_send && self.transport.is_some() {
                    self.next_repeat_at =
                        Instant::now().checked_add(Duration::from_millis(self.repeat_interval_ms));
                }
            }
            Ok(_) => {}
            Err(e) => {
                self.last_notice = e;
                self.title_dirty = true;
            }
        }
    }

    pub fn top_bar_height(&self, total_h: u16) -> u16 {
        1u16.min(total_h)
    }

    pub fn top_settings_height(&self, total_h: u16) -> u16 {
        if self.in_settings && total_h >= 6 {
            14u16.min(total_h.saturating_sub(3) / 2).max(4)
        } else {
            0
        }
    }

    pub fn bottom_bar_height(&self, total_h: u16) -> u16 {
        if self.show_input_box && total_h >= 2 { 1 } else { 0 }
    }

    pub fn bottom_input_height(&self, total_w: u16, total_h: u16) -> u16 {
        if !self.show_input_box {
            return 0;
        }
        let used = self.top_bar_height(total_h)
            + self.top_settings_height(total_h)
            + self.bottom_bar_height(total_h);
        let avail = total_h.saturating_sub(used + 1);
        if avail < 2 {
            0
        } else {
            let content_w = total_w.saturating_sub(2);
            let wrapped_lines = ui::wrap_input_line_count(&self.pre_input_buf, content_w);
            let max_auto_lines = (avail.saturating_sub(1) as usize / 2).clamp(1, 8);
            let auto_h = (wrapped_lines.min(max_auto_lines) as u16).saturating_add(1);
            auto_h.max(self.input_box_height).clamp(2, avail)
        }
    }

    pub fn term_height(&self, total_w: u16, total_h: u16) -> u16 {
        total_h
            .saturating_sub(
                self.top_bar_height(total_h)
                    + self.top_settings_height(total_h)
                    + self.bottom_input_height(total_w, total_h)
                    + self.bottom_bar_height(total_h),
            )
            .max(1)
    }

    fn select_or_toggle_tab(&mut self, tab: SettingsTab) {
        if self.in_settings && self.active_tab == tab {
            self.in_settings = false;
            self.focus_input_in_split = false;
            self.dropdown = None;
            if self.editing_item.is_some() {
                self.commit_inline_edit();
            }
            if !self.show_input_box {
                self.focus_terminal = true;
            }
        } else {
            self.panel_collapsed = false;
            self.focus_terminal = false;
            self.in_settings = true;
            self.active_tab = tab;
            self.settings_scroll = 0;
            self.focus_input_in_split = false;
            self.dropdown = None;
            self.editing_item = None;
            self.selected_item =
                SettingItem::scroll_items_for(tab, self.is_network, self.net_cfg.protocol)
                    .into_iter()
                    .next()
                    .unwrap_or(SettingItem::TransportMode);
        }
    }

    fn set_resize_cursor(&mut self, enable: bool) {
        if self.mouse_resize_cursor != enable {
            self.mouse_resize_cursor = enable;
            let mut out = io::stdout();
            let seq: &[u8] = if enable {
                b"\x1b]22;ns-resize\x07"
            } else {
                b"\x1b]22;\x07"
            };
            let _ = out.write_all(seq);
            let _ = out.flush();
        }
    }

    fn handle_toggle_click(&mut self, item: SettingItem) {
        let now = Instant::now();
        let is_double = self.last_toggle_click.is_some_and(|(prev, t)| {
            prev == item && now.duration_since(t) <= Duration::from_millis(450)
        });
        if is_double {
            self.last_toggle_click = None;
            self.activate_setting(item);
        } else {
            self.last_toggle_click = Some((item, now));
        }
    }

    fn apply_scrollbar_drag(&mut self, target: ScrollbarTarget, row: u16, hitmap: &HitMap) {
        let Some(sb) = hitmap.scrollbar_for(target) else {
            return;
        };
        let next = sb.scroll_for_row(row);
        match target {
            ScrollbarTarget::Terminal => {
                let target_sb = sb.max_scroll.saturating_sub(next);
                if self.search_open && self.search_filter && !self.pre_input_buf.is_empty() {
                    self.filter_scroll = target_sb;
                } else {
                    self.term_parser.screen_mut().set_scrollback(target_sb);
                }
            }
            ScrollbarTarget::Settings => {
                self.settings_scroll = next;
            }
            ScrollbarTarget::Input => {
                self.input_scroll = next;
                self.input_follow_bottom = next >= sb.max_scroll;
            }
            ScrollbarTarget::Dropdown => {
                if let Some(dd) = self.dropdown.as_mut() {
                    dd.scroll = next;
                }
            }
        }
    }

    fn step_scrollbar(&mut self, target: ScrollbarTarget, delta: isize, sb: &ui::ScrollbarInfo) {
        match target {
            ScrollbarTarget::Terminal => {
                if self.search_open && self.search_filter && !self.pre_input_buf.is_empty() {
                    if delta < 0 {
                        self.filter_scroll =
                            self.filter_scroll.saturating_add(1).min(sb.max_scroll);
                    } else {
                        self.filter_scroll = self.filter_scroll.saturating_sub(1);
                    }
                } else {
                    self.scroll_terminal_by(-delta);
                }
            }
            ScrollbarTarget::Settings => {
                if delta < 0 {
                    self.settings_scroll = self.settings_scroll.saturating_sub(1);
                } else {
                    self.settings_scroll =
                        self.settings_scroll.saturating_add(1).min(sb.max_scroll);
                }
            }
            ScrollbarTarget::Input => {
                if delta < 0 {
                    self.input_scroll = self.input_scroll.saturating_sub(1);
                    self.input_follow_bottom = false;
                } else {
                    self.input_scroll = self.input_scroll.saturating_add(1).min(sb.max_scroll);
                    self.input_follow_bottom = self.input_scroll >= sb.max_scroll;
                }
            }
            ScrollbarTarget::Dropdown => {
                if let Some(dd) = self.dropdown.as_mut() {
                    if delta < 0 {
                        dd.scroll = dd.scroll.saturating_sub(1);
                    } else {
                        dd.scroll = dd.scroll.saturating_add(1).min(sb.max_scroll);
                    }
                }
            }
        }
    }

    pub(crate) fn lang(&self) -> Lang {
        self.language_mode.resolve()
    }

    pub(crate) fn is_button_pressed(&self, btn: PressedButton) -> bool {
        self.pressed_btn == Some(btn)
            || self
                .button_flash
                .is_some_and(|(b, t)| b == btn && t.elapsed() < Duration::from_millis(100))
    }

    fn hovered_button(&self, col: u16, row: u16, hitmap: &HitMap) -> Option<PressedButton> {
        if let Some(action) = hitmap.hit_pre_input_button(col, row) {
            return Some(PressedButton::PreInput(action));
        }
        if !self.is_collapsed()
            && self.in_settings
            && !hitmap.in_dropdown(col, row)
            && hitmap.hit_test(col, row) == Some(SettingItem::ConnectToggle)
        {
            return Some(PressedButton::ConnectToggle);
        }
        None
    }

    fn execute_pre_input_action(&mut self, action: PreInputAction) {
        self.focus_terminal = false;
        self.term_sel = None;
        self.set_resize_cursor(false);
        match action {
            PreInputAction::Send => self.send_pre_input(),
            PreInputAction::ClearSend => {
                self.pre_input_clear();
            }
            PreInputAction::ClearRx => self.clear_screen(),
            PreInputAction::ToggleStatsMode => {
                self.show_transfer_rate = !self.show_transfer_rate;
            }
            PreInputAction::TabConnection => self.select_or_toggle_tab(SettingsTab::Connection),
            PreInputAction::TabAdvanced => self.select_or_toggle_tab(SettingsTab::Advanced),
            PreInputAction::Search => {
                if self.search_open {
                    self.search_open = false;
                    self.clear_search_results();
                } else {
                    self.search_open = true;
                    self.recompute_search();
                }
                if self.show_input_box {
                    self.focus_input_in_split = true;
                }
            }
            PreInputAction::SearchRegex => {
                self.search_regex = !self.search_regex;
                self.recompute_search();
            }
            PreInputAction::SearchCase => {
                self.search_case_sensitive = !self.search_case_sensitive;
                self.recompute_search();
            }
            PreInputAction::SearchFilter => {
                self.search_filter = !self.search_filter;
                self.recompute_search();
            }
            PreInputAction::SearchPrev => self.step_search(-1),
            PreInputAction::SearchNext => self.step_search(1),
            PreInputAction::CancelTransfer => self.cancel_transfer(),
            PreInputAction::Quit => self.should_quit = true,
        }
    }

    fn send_mouse_report(&mut self, mouse: MouseEvent, hitmap: &HitMap) -> bool {
        let mode = self.term_parser.screen().mouse_protocol_mode();
        if mode == vt100::MouseProtocolMode::None || mouse.modifiers.contains(KeyModifiers::SHIFT) {
            return false;
        }
        if !hitmap.in_term_area(mouse.column, mouse.row) || hitmap.in_dropdown(mouse.column, mouse.row) {
            return false;
        }
        let enc = self.term_parser.screen().mouse_protocol_encoding();
        let (term_rows, term_cols) = self.term_parser.screen().size();
        let col = mouse
            .column
            .saturating_sub(hitmap.term_area.x)
            .min(term_cols.get().saturating_sub(1));
        let row = mouse
            .row
            .saturating_sub(hitmap.term_area.y)
            .min(term_rows.get().saturating_sub(1));

        let mut mod_bits: u8 = 0;
        if mouse.modifiers.contains(KeyModifiers::ALT) {
            mod_bits |= 8;
        }
        if mouse.modifiers.contains(KeyModifiers::CONTROL) {
            mod_bits |= 16;
        }

        let (cb, is_release): (u8, bool) = match mouse.kind {
            MouseEventKind::Down(btn) => {
                let b = match btn {
                    MouseButton::Left => 0,
                    MouseButton::Middle => 1,
                    MouseButton::Right => 2,
                };
                (b | mod_bits, false)
            }
            MouseEventKind::Up(btn) => {
                if mode == vt100::MouseProtocolMode::Press {
                    return false;
                }
                let b = if enc == vt100::MouseProtocolEncoding::Sgr {
                    match btn {
                        MouseButton::Left => 0,
                        MouseButton::Middle => 1,
                        MouseButton::Right => 2,
                    }
                } else {
                    3
                };
                (b | mod_bits, true)
            }
            MouseEventKind::Drag(btn) => {
                if !matches!(
                    mode,
                    vt100::MouseProtocolMode::ButtonMotion | vt100::MouseProtocolMode::AnyMotion
                ) {
                    return false;
                }
                let b = match btn {
                    MouseButton::Left => 0,
                    MouseButton::Middle => 1,
                    MouseButton::Right => 2,
                };
                (b | 32 | mod_bits, false)
            }
            MouseEventKind::Moved => {
                if mode != vt100::MouseProtocolMode::AnyMotion {
                    return false;
                }
                (3 | 32 | mod_bits, false)
            }
            MouseEventKind::ScrollUp => (64 | mod_bits, false),
            MouseEventKind::ScrollDown => (65 | mod_bits, false),
            _ => return false,
        };

        let bytes = match enc {
            vt100::MouseProtocolEncoding::Sgr => {
                let suffix = if is_release { 'm' } else { 'M' };
                format!("\x1b[<{};{};{}{}", cb, col + 1, row + 1, suffix).into_bytes()
            }
            vt100::MouseProtocolEncoding::Default | vt100::MouseProtocolEncoding::Utf8 => {
                let x = 32u16.saturating_add(col + 1).min(255) as u8;
                let y = 32u16.saturating_add(row + 1).min(255) as u8;
                vec![0x1B, b'[', b'M', 32u8.saturating_add(cb), x, y]
            }
        };
        self.send_bytes(bytes);
        true
    }

    fn handle_mouse(&mut self, mouse: MouseEvent, hitmap: &HitMap) {
        if self.is_collapsed() {
            self.resizing_input_box = false;
            if self.dragging_scrollbar != Some(ScrollbarTarget::Terminal) {
                self.dragging_scrollbar = None;
            }
        }

        if !self.selecting_terminal
            && !self.resizing_input_box
            && self.dragging_scrollbar.is_none()
            && self.press_origin_btn.is_none()
            && self.send_mouse_report(mouse, hitmap)
        {
            return;
        }

        let on_drag_border = self.show_input_box
            && hitmap.pre_input_top_y == Some(mouse.row)
            && hitmap.hit_pre_input_button(mouse.column, mouse.row).is_none();

        match mouse.kind {
            MouseEventKind::Moved => {
                if let Some(origin) = self.press_origin_btn {
                    let hovered = self.hovered_button(mouse.column, mouse.row, hitmap);
                    self.pressed_btn = if hovered == Some(origin) {
                        Some(origin)
                    } else {
                        None
                    };
                }
                self.set_resize_cursor(self.resizing_input_box || on_drag_border);
                return;
            }
            MouseEventKind::Drag(MouseButton::Left) if self.press_origin_btn.is_some() => {
                if let Some(origin) = self.press_origin_btn {
                    let hovered = self.hovered_button(mouse.column, mouse.row, hitmap);
                    self.pressed_btn = if hovered == Some(origin) {
                        Some(origin)
                    } else {
                        None
                    };
                }
                return;
            }
            MouseEventKind::Drag(MouseButton::Left) if self.resizing_input_box => {
                let (_, th) = crossterm::terminal::size().unwrap_or((80, 24));
                let used_top = self.top_bar_height(th) + self.top_settings_height(th) + 1;
                let bottom_bar_h = self.bottom_bar_height(th);
                let min_h = 2u16.min(th);
                let max_h = th.saturating_sub(used_top + bottom_bar_h).max(min_h);
                let new_h = th
                    .saturating_sub(bottom_bar_h)
                    .saturating_sub(mouse.row)
                    .clamp(min_h, max_h);
                if new_h != self.input_box_height {
                    self.input_box_height = new_h;
                }
                return;
            }
            MouseEventKind::Drag(MouseButton::Left) if self.selecting_terminal => {
                self.term_sel_drag_pos = Some((mouse.column, mouse.row));
                let delta = self.edge_scroll_delta(mouse.row, hitmap);
                if delta != 0 {
                    self.scroll_terminal_by(delta);
                }
                self.update_term_selection_at(mouse.column, mouse.row, hitmap);
                return;
            }
            MouseEventKind::Drag(MouseButton::Left) if self.selecting_input => {
                if let Some(pos) = self.input_byte_at(mouse.column, mouse.row, hitmap) {
                    self.pre_input_cursor = pos;
                }
                return;
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(target) = self.dragging_scrollbar {
                    self.apply_scrollbar_drag(target, mouse.row, hitmap);
                    return;
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if let Some(origin) = self.press_origin_btn.take() {
                    self.pressed_btn = None;
                    let hovered = self.hovered_button(mouse.column, mouse.row, hitmap);
                    if hovered == Some(origin) {
                        self.button_flash = Some((origin, Instant::now()));
                        match origin {
                            PressedButton::PreInput(action) => {
                                self.execute_pre_input_action(action);
                            }
                            PressedButton::ConnectToggle => {
                                self.toggle_connection();
                            }
                        }
                    }
                    return;
                }
                if self.resizing_input_box {
                    self.resizing_input_box = false;
                    self.set_resize_cursor(on_drag_border);
                    return;
                }
                if self.dragging_scrollbar.take().is_some() {
                    return;
                }
                if self.selecting_input {
                    self.selecting_input = false;
                    if self.pre_input_selection().is_none() {
                        self.pre_input_sel_anchor = None;
                    }
                    return;
                }
                if self.selecting_terminal {
                    let mode = self.term_sel_mode;
                    self.selecting_terminal = false;
                    self.term_sel_drag_pos = None;
                    if let Some(sel) = self.term_sel {
                        if sel.0 != sel.1 || mode != TermSelMode::Char {
                            self.copy_selection(sel);
                        } else {
                            self.term_sel = None;
                        }
                    }
                    return;
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                if hitmap.in_term_area(mouse.column, mouse.row)
                    && !hitmap.in_dropdown(mouse.column, mouse.row)
                {
                    if self.editing_item.is_some() {
                        self.commit_inline_edit();
                    }
                    self.dropdown = None;
                    self.in_settings = false;
                    self.focus_input_in_split = false;
                    if let Some(sel) = self.term_sel.take() {
                        self.copy_selection(sel);
                    } else {
                        self.paste_clipboard_to_terminal();
                    }
                    return;
                } else if self.show_input_box
                    && hitmap.in_input_area(mouse.column, mouse.row)
                {
                    self.focus_terminal = false;
                    self.focus_input_in_split = true;
                    self.paste_from_clipboard();
                    return;
                }
            }
            MouseEventKind::Down(MouseButton::Middle)
                if hitmap.in_term_area(mouse.column, mouse.row)
                    && !hitmap.in_dropdown(mouse.column, mouse.row) =>
            {
                if self.editing_item.is_some() {
                    self.commit_inline_edit();
                }
                self.dropdown = None;
                self.in_settings = false;
                self.focus_input_in_split = false;
                self.paste_clipboard_to_terminal();
                return;
            }
            _ => {}
        }

        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            if let Some((target, sb)) = hitmap.hit_scrollbar(mouse.column, mouse.row) {
                self.focus_terminal = false;
                self.term_sel = None;
                if sb.rect.height >= 3 && mouse.row == sb.rect.y {
                    self.step_scrollbar(target, -1, &sb);
                    return;
                }
                if sb.rect.height >= 3 && mouse.row == sb.rect.y + sb.rect.height - 1 {
                    self.step_scrollbar(target, 1, &sb);
                    return;
                }
                self.dragging_scrollbar = Some(target);
                self.apply_scrollbar_drag(target, mouse.row, hitmap);
                return;
            }
            if let Some(action) = hitmap.hit_pre_input_button(mouse.column, mouse.row) {
                let btn = PressedButton::PreInput(action);
                self.pressed_btn = Some(btn);
                self.press_origin_btn = Some(btn);
                self.focus_terminal = false;
                self.term_sel = None;
                self.set_resize_cursor(false);
                return;
            }
            if on_drag_border {
                self.focus_terminal = false;
                self.term_sel = None;
                self.resizing_input_box = true;
                self.set_resize_cursor(true);
                return;
            }
            if hitmap.in_term_area(mouse.column, mouse.row) && !hitmap.in_dropdown(mouse.column, mouse.row) {
                if self.editing_item.is_some() {
                    self.commit_inline_edit();
                }
                self.dropdown = None;
                self.in_settings = false;
                self.focus_input_in_split = false;
                self.focus_terminal = true;
                let (term_rows, term_cols) = self.term_parser.screen().size();
                let max_c = term_cols.get().saturating_sub(1);
                let c = mouse
                    .column
                    .saturating_sub(hitmap.term_area.x)
                    .min(max_c);
                let r = mouse
                    .row
                    .saturating_sub(hitmap.term_area.y)
                    .min(term_rows.get().saturating_sub(1));
                let live_r = r as isize - self.term_parser.screen().scrollback() as isize;
                if mouse.modifiers.contains(KeyModifiers::SHIFT)
                    && let Some(anchor) = self.term_sel_anchor
                {
                    self.term_sel_mode = TermSelMode::Char;
                    self.term_sel_anchor_span = None;
                    self.selecting_terminal = true;
                    self.term_sel_drag_pos = Some((mouse.column, mouse.row));
                    self.term_sel = Some((anchor, (c, live_r)));
                    return;
                }
                let clicks = self.record_click_count(mouse.column, mouse.row);
                if clicks == 3 {
                    let span = ((0, live_r), (max_c, live_r));
                    self.term_sel_mode = TermSelMode::Line;
                    self.term_sel_anchor = Some(span.0);
                    self.term_sel_anchor_span = Some(span);
                    self.selecting_terminal = true;
                    self.term_sel_drag_pos = Some((mouse.column, mouse.row));
                    self.term_sel = Some(span);
                } else if clicks == 2 {
                    let span = self.word_span_at(c, live_r, max_c);
                    self.term_sel_mode = TermSelMode::Word;
                    self.term_sel_anchor = Some(span.0);
                    self.term_sel_anchor_span = Some(span);
                    self.selecting_terminal = true;
                    self.term_sel_drag_pos = Some((mouse.column, mouse.row));
                    self.term_sel = Some(span);
                } else {
                    self.term_sel_mode = TermSelMode::Char;
                    self.term_sel_anchor = Some((c, live_r));
                    self.term_sel_anchor_span = None;
                    self.selecting_terminal = true;
                    self.term_sel_drag_pos = Some((mouse.column, mouse.row));
                    self.term_sel = None;
                }
                return;
            }
            self.term_sel = None;
            self.focus_terminal = false;
            if self.show_input_box && hitmap.in_input_area(mouse.column, mouse.row) {
                if self.editing_item.is_some() {
                    self.commit_inline_edit();
                }
                self.dropdown = None;
                if self.in_settings {
                    self.focus_input_in_split = true;
                }
                let clicks = self.record_click_count(mouse.column, mouse.row);
                if let Some(pos) = self.input_byte_at(mouse.column, mouse.row, hitmap) {
                    let pos = self.pre_input_buf.floor_char_boundary(pos);
                    if clicks == 3 {
                        let ls = self.pre_input_buf[..pos].rfind('\n').map_or(0, |p| p + 1);
                        let le = self.pre_input_buf[pos..]
                            .find('\n')
                            .map_or(self.pre_input_buf.len(), |p| pos + p);
                        self.pre_input_sel_anchor = Some(ls);
                        self.pre_input_cursor = le;
                        self.selecting_input = false;
                    } else if clicks == 2 {
                        let (sb, eb) = Self::word_range_at(&self.pre_input_buf, pos);
                        self.pre_input_sel_anchor = Some(sb);
                        self.pre_input_cursor = eb;
                        self.selecting_input = false;
                    } else {
                        self.pre_input_cursor = pos;
                        self.pre_input_sel_anchor = Some(pos);
                        self.selecting_input = true;
                    }
                }
                return;
            }
        }

        let in_term_or_sb = (hitmap.in_term_area(mouse.column, mouse.row)
            || hitmap
                .hit_scrollbar(mouse.column, mouse.row)
                .is_some_and(|(t, _)| t == ScrollbarTarget::Terminal))
            && !hitmap.in_dropdown(mouse.column, mouse.row);

        if matches!(mouse.kind, MouseEventKind::ScrollUp) && in_term_or_sb {
            if self.search_open && self.search_filter && !self.pre_input_buf.is_empty() {
                let h = self.term_parser.screen().size().0.get() as usize;
                let max_scroll = self.filter_lines.len().saturating_sub(h);
                self.filter_scroll = self.filter_scroll.saturating_add(3).min(max_scroll);
                return;
            }
            if self.term_parser.screen().alternate_screen() && !self.selecting_terminal {
                let seq = if self.term_parser.screen().application_cursor() {
                    b"\x1bOA\x1bOA\x1bOA"
                } else {
                    b"\x1b[A\x1b[A\x1b[A"
                };
                self.send_bytes(seq.to_vec());
                return;
            }
            self.scroll_terminal_by(3);
            if self.selecting_terminal {
                self.term_sel_drag_pos = Some((mouse.column, mouse.row));
                self.update_term_selection_at(mouse.column, mouse.row, hitmap);
            }
            return;
        }
        if matches!(mouse.kind, MouseEventKind::ScrollDown) && in_term_or_sb {
            if self.search_open && self.search_filter && !self.pre_input_buf.is_empty() {
                self.filter_scroll = self.filter_scroll.saturating_sub(3);
                return;
            }
            if self.term_parser.screen().alternate_screen() && !self.selecting_terminal {
                let seq = if self.term_parser.screen().application_cursor() {
                    b"\x1bOB\x1bOB\x1bOB"
                } else {
                    b"\x1b[B\x1b[B\x1b[B"
                };
                self.send_bytes(seq.to_vec());
                return;
            }
            self.scroll_terminal_by(-3);
            if self.selecting_terminal {
                self.term_sel_drag_pos = Some((mouse.column, mouse.row));
                self.update_term_selection_at(mouse.column, mouse.row, hitmap);
            }
            return;
        }

        if matches!(mouse.kind, MouseEventKind::ScrollUp)
            && self.show_input_box
            && hitmap.in_input_area(mouse.column, mouse.row)
        {
            let cur = if self.input_follow_bottom {
                hitmap.input_max_scroll
            } else {
                self.input_scroll.min(hitmap.input_max_scroll)
            };
            self.input_scroll = cur.saturating_sub(1);
            self.input_follow_bottom = false;
            return;
        }
        if matches!(mouse.kind, MouseEventKind::ScrollDown)
            && self.show_input_box
            && hitmap.in_input_area(mouse.column, mouse.row)
        {
            if !self.input_follow_bottom {
                let next = self.input_scroll + 1;
                if next >= hitmap.input_max_scroll {
                    self.input_scroll = hitmap.input_max_scroll;
                    self.input_follow_bottom = true;
                } else {
                    self.input_scroll = next;
                }
            }
            return;
        }

        if self.is_collapsed() || !self.in_settings {
            return;
        }

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if hitmap.in_settings_area(mouse.column, mouse.row)
                    || hitmap.in_dropdown(mouse.column, mouse.row)
                {
                    self.focus_input_in_split = false;
                }
                if let Some(idx) = hitmap.hit_dropdown_row(mouse.column, mouse.row) {
                    self.last_toggle_click = None;
                    self.apply_dropdown_choice(idx);
                } else if hitmap.in_dropdown(mouse.column, mouse.row) {
                    self.last_toggle_click = None;
                    // Clicked border of dropdown
                } else if let Some(item) = hitmap.hit_switch(mouse.column, mouse.row) {
                    if self.editing_item.is_some() && self.editing_item != Some(item) {
                        self.commit_inline_edit();
                    }
                    self.dropdown = None;
                    self.selected_item = item;
                    self.handle_toggle_click(item);
                } else if let Some(item) = hitmap.hit_test(mouse.column, mouse.row) {
                    if self.editing_item.is_some() && self.editing_item != Some(item) {
                        self.commit_inline_edit();
                    }
                    if self.dropdown.as_ref().is_some_and(|d| d.item != item) {
                        self.dropdown = None;
                    }
                    self.selected_item = item;
                    if item == SettingItem::ConnectToggle {
                        self.last_toggle_click = None;
                        self.pressed_btn = Some(PressedButton::ConnectToggle);
                        self.press_origin_btn = Some(PressedButton::ConnectToggle);
                    } else if item.is_toggle() {
                        self.handle_toggle_click(item);
                    } else {
                        self.last_toggle_click = None;
                        self.activate_setting(item);
                    }
                } else {
                    self.last_toggle_click = None;
                    self.dropdown = None;
                }
            }
            MouseEventKind::ScrollUp => {
                if let Some(dd) = self.dropdown.as_mut() {
                    dd.scroll = dd.scroll.saturating_sub(1);
                } else {
                    self.settings_scroll = self.settings_scroll.saturating_sub(1);
                }
            }
            MouseEventKind::ScrollDown => {
                if let Some(dd_item) = self.dropdown.as_ref().map(|d| d.item) {
                    let total = self.dropdown_options(dd_item).len();
                    let max_scroll = total.saturating_sub(hitmap.dropdown_visible_rows.max(1));
                    if let Some(dd) = self.dropdown.as_mut() {
                        dd.scroll = (dd.scroll + 1).min(max_scroll);
                    }
                } else {
                    let total = SettingItem::scroll_items_for(
                        self.active_tab,
                        self.is_network,
                        self.net_cfg.protocol,
                    )
                    .len();
                    let max_scroll = total.saturating_sub(hitmap.visible_rows.max(1));
                    self.settings_scroll = (self.settings_scroll + 1).min(max_scroll);
                }
            }
            _ => {}
        }
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[derive(Clone, Copy)]
struct TerminalCaps {
    is_remote_or_mux: bool,
    supports_kitty_keyboard: bool,
}

impl TerminalCaps {
    fn detect() -> Self {
        static CACHE: OnceLock<TerminalCaps> = OnceLock::new();
        *CACHE.get_or_init(|| {
            let is_ssh = std::env::var_os("SSH_TTY").is_some()
                || std::env::var_os("SSH_CONNECTION").is_some();
            let is_tmux = std::env::var_os("TMUX_PANE").is_some();
            let term_program = std::env::var("TERM_PROGRAM").unwrap_or_default();
            let wt = std::env::var_os("WT_SESSION").is_some();
            let supports_kitty_keyboard = !is_tmux
                && (wt
                    || matches!(
                        term_program.as_str(),
                        "WezTerm" | "kitty" | "ghostty" | "iTerm.app" | "vscode"
                    ));
            Self {
                is_remote_or_mux: is_ssh || is_tmux,
                supports_kitty_keyboard,
            }
        })
    }
}

fn write_clipboard(text: &str) -> bool {
    const OSC52_MAX_RAW_BYTES: usize = 100_000;
    let mut ok = Clipboard::new()
        .and_then(|mut cb| cb.set_text(text.to_string()))
        .is_ok();
    if (!ok || TerminalCaps::detect().is_remote_or_mux) && text.len() <= OSC52_MAX_RAW_BYTES {
        let osc52 = format!("\x1b]52;c;{}\x07", base64_encode(text.as_bytes()));
        let mut out = io::stdout();
        if out.write_all(osc52.as_bytes()).is_ok() && out.flush().is_ok() {
            ok = true;
        }
    }
    ok
}

fn to_ct_color(c: RtColor) -> CtColor {
    match c {
        RtColor::Reset => CtColor::Reset,
        RtColor::Black => CtColor::Black,
        RtColor::Red => CtColor::DarkRed,
        RtColor::Green => CtColor::DarkGreen,
        RtColor::Yellow => CtColor::DarkYellow,
        RtColor::Blue => CtColor::DarkBlue,
        RtColor::Magenta => CtColor::DarkMagenta,
        RtColor::Cyan => CtColor::DarkCyan,
        RtColor::Gray => CtColor::Grey,
        RtColor::DarkGray => CtColor::DarkGrey,
        RtColor::LightRed => CtColor::Red,
        RtColor::LightGreen => CtColor::Green,
        RtColor::LightYellow => CtColor::Yellow,
        RtColor::LightBlue => CtColor::Blue,
        RtColor::LightMagenta => CtColor::Magenta,
        RtColor::LightCyan => CtColor::Cyan,
        RtColor::White => CtColor::White,
        RtColor::Rgb(r, g, b) => CtColor::Rgb { r, g, b },
        RtColor::Indexed(i) => CtColor::AnsiValue(i),
    }
}

fn is_default_blank(cell: &ratatui::buffer::Cell) -> bool {
    cell.symbol() == " " && cell.bg == RtColor::Reset && cell.modifier.is_empty()
}

fn flush_box_buffer(
    stdout: &mut io::Stdout,
    buf: &Buffer,
    prev: Option<&Buffer>,
) -> io::Result<()> {
    let area = buf.area;
    let use_diff = prev.is_some_and(|p| p.area == area);
    queue!(stdout, Hide)?;
    for row in area.y..area.y + area.height {
        let mut last_nonblank = area.x;
        let mut has_nonblank = false;
        let mut scan_col = area.x;
        while scan_col < area.x + area.width {
            let cell = &buf[(scan_col, row)];
            let w = ui::display_width(cell.symbol()).max(1) as u16;
            if !is_default_blank(cell) {
                last_nonblank = scan_col + w;
                has_nonblank = true;
            }
            scan_col += w;
        }
        let clear_start = if has_nonblank {
            last_nonblank.min(area.x + area.width)
        } else {
            area.x
        };

        let mut col = area.x;
        let mut expected_col: Option<u16> = None;
        let mut force_redraw_until = area.x;
        let mut cur_fg = CtColor::Reset;
        let mut cur_bg = CtColor::Reset;
        let mut cur_mod = Modifier::empty();
        while col < clear_start {
            let cell = &buf[(col, row)];
            let sym = cell.symbol();
            let w = ui::display_width(sym).max(1) as u16;
            if use_diff && let Some(p) = prev {
                let prev_cell = &p[(col, row)];
                let prev_w = ui::display_width(prev_cell.symbol()).max(1) as u16;
                if prev_w > w {
                    force_redraw_until = force_redraw_until.max(col + prev_w);
                }
                if col >= force_redraw_until && *prev_cell == *cell {
                    col += w;
                    expected_col = None;
                    continue;
                }
            }
            if expected_col != Some(col) {
                queue!(stdout, MoveTo(col, row))?;
            }
            if cell.modifier != cur_mod {
                queue!(stdout, SetAttribute(Attribute::Reset))?;
                if cell.modifier.contains(Modifier::BOLD) {
                    queue!(stdout, SetAttribute(Attribute::Bold))?;
                }
                if cell.modifier.contains(Modifier::DIM) {
                    queue!(stdout, SetAttribute(Attribute::Dim))?;
                }
                if cell.modifier.contains(Modifier::ITALIC) {
                    queue!(stdout, SetAttribute(Attribute::Italic))?;
                }
                if cell.modifier.contains(Modifier::UNDERLINED) {
                    queue!(stdout, SetAttribute(Attribute::Underlined))?;
                }
                if cell.modifier.contains(Modifier::REVERSED) {
                    queue!(stdout, SetAttribute(Attribute::Reverse))?;
                }
                cur_mod = cell.modifier;
                cur_fg = CtColor::Reset;
                cur_bg = CtColor::Reset;
            }
            let fg = to_ct_color(cell.fg);
            let bg = to_ct_color(cell.bg);
            if fg != cur_fg {
                queue!(stdout, SetForegroundColor(fg))?;
                cur_fg = fg;
            }
            if bg != cur_bg {
                queue!(stdout, SetBackgroundColor(bg))?;
                cur_bg = bg;
            }
            if sym.is_empty() {
                queue!(stdout, Print(" "))?;
                col += 1;
                expected_col = Some(col);
            } else {
                queue!(stdout, Print(sym))?;
                col += w;
                expected_col = if sym.is_ascii() { Some(col) } else { None };
            }
        }
        if clear_start < area.x + area.width {
            let wide_overlaps_tail = prev.filter(|_| use_diff).is_some_and(|p| {
                let mut c = area.x;
                while c < clear_start {
                    let pc = &p[(c, row)];
                    let pw = ui::display_width(pc.symbol()).max(1) as u16;
                    if c + pw > clear_start {
                        return true;
                    }
                    c += pw;
                }
                false
            });
            let need_clear = if let Some(p) = prev.filter(|_| use_diff) {
                (clear_start..area.x + area.width).any(|c| p[(c, row)] != buf[(c, row)])
                    || force_redraw_until > clear_start
                    || wide_overlaps_tail
            } else {
                true
            };
            if need_clear {
                if expected_col != Some(clear_start) {
                    queue!(stdout, MoveTo(clear_start, row))?;
                }
                queue!(stdout, ResetColor, Clear(ClearType::UntilNewLine))?;
            }
        }
        if cur_fg != CtColor::Reset || cur_bg != CtColor::Reset || !cur_mod.is_empty() {
            queue!(stdout, ResetColor)?;
        }
    }
    stdout.flush()
}

struct WinCsiUSeq {
    buf: Vec<KeyEvent>,
    started_at: Option<Instant>,
}

impl WinCsiUSeq {
    const TARGET: [KeyCode; 7] = [
        KeyCode::Esc,
        KeyCode::Char('['),
        KeyCode::Char('1'),
        KeyCode::Char('3'),
        KeyCode::Char(';'),
        KeyCode::Char('2'),
        KeyCode::Char('u'),
    ];
    const TIMEOUT: Duration = Duration::from_millis(50);

    fn new() -> Self {
        Self {
            buf: Vec::with_capacity(7),
            started_at: None,
        }
    }

    fn feed(&mut self, key: KeyEvent) -> Vec<KeyEvent> {
        let idx = self.buf.len();
        let expected = Self::TARGET[idx];
        let matches = key.code == expected
            && (idx == 0 || !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT));
        if matches {
            if idx == 0 {
                self.started_at = Some(Instant::now());
            }
            self.buf.push(key);
            if self.buf.len() == Self::TARGET.len() {
                self.buf.clear();
                self.started_at = None;
                return vec![KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT)];
            }
            Vec::new()
        } else if self.buf.is_empty() {
            vec![key]
        } else {
            let mut out = std::mem::take(&mut self.buf);
            self.started_at = None;
            if key.code == KeyCode::Esc {
                self.started_at = Some(Instant::now());
                self.buf.push(key);
            } else {
                out.push(key);
            }
            out
        }
    }

    fn take_expired(&mut self) -> Vec<KeyEvent> {
        if self
            .started_at
            .is_some_and(|t| t.elapsed() >= Self::TIMEOUT)
        {
            self.started_at = None;
            std::mem::take(&mut self.buf)
        } else {
            Vec::new()
        }
    }
}

#[cfg(windows)]
fn ensure_win32_vt_output() {
    unsafe extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> isize;
        fn GetConsoleMode(h_console_handle: isize, lp_mode: *mut u32) -> i32;
        fn SetConsoleMode(h_console_handle: isize, dw_mode: u32) -> i32;
    }
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const ENABLE_PROCESSED_OUTPUT: u32 = 0x0001;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
    let h = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    if h != 0 && h != -1 {
        let mut mode = 0u32;
        if unsafe { GetConsoleMode(h, &mut mode) } != 0 {
            let _ = unsafe {
                SetConsoleMode(
                    h,
                    mode | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
                )
            };
        }
    }
}

#[cfg(windows)]
static ORIG_WIN32_IN_MODE: OnceLock<u32> = OnceLock::new();

#[cfg(windows)]
fn setup_win32_console() {
    unsafe extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> isize;
        fn GetConsoleMode(h_console_handle: isize, lp_mode: *mut u32) -> i32;
        fn SetConsoleMode(h_console_handle: isize, dw_mode: u32) -> i32;
    }
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const ENABLE_VIRTUAL_TERMINAL_INPUT: u32 = 0x0200;

    ensure_win32_vt_output();

    let h_in = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    if h_in != 0 && h_in != -1 {
        let mut mode = 0u32;
        if unsafe { GetConsoleMode(h_in, &mut mode) } != 0 {
            let _ = ORIG_WIN32_IN_MODE.set(mode);
            let _ = unsafe { SetConsoleMode(h_in, mode | ENABLE_VIRTUAL_TERMINAL_INPUT) };
        }
        if std::env::var_os("WT_SESSION").is_some() || std::env::var_os("TERM_PROGRAM").is_some() {
            let mut out = io::stdout();
            let _ = out.write_all(b"\x1b[?9001h");
            let _ = out.flush();
        }
    }
}

#[cfg(windows)]
fn restore_win32_input_mode() {
    unsafe extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> isize;
        fn SetConsoleMode(h_console_handle: isize, dw_mode: u32) -> i32;
    }
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    if let Some(&orig) = ORIG_WIN32_IN_MODE.get() {
        let h_in = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        if h_in != 0 && h_in != -1 {
            unsafe {
                SetConsoleMode(h_in, orig);
            }
        }
    }
}

#[cfg(windows)]
fn flush_win32_input_buffer() {
    unsafe extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> isize;
        fn FlushConsoleInputBuffer(h_console_input: isize) -> i32;
    }
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    let h = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    if h != 0 && h != -1 {
        unsafe {
            FlushConsoleInputBuffer(h);
        }
    }
}

fn restore_terminal() {
    let _ = disable_raw_mode();
    let mut out = io::stdout();
    let _ = out.write_all(b"\x1b]22;\x07");
    #[cfg(windows)]
    let _ = out.write_all(b"\x1b[?9001l");
    let _ = out.flush();
    if TerminalCaps::detect().supports_kitty_keyboard {
        let _ = execute!(out, PopKeyboardEnhancementFlags);
        let _ = out.write_all(b"\x1b[<u");
        let _ = out.flush();
    }
    let _ = execute!(
        out,
        SetCursorStyle::DefaultUserShape,
        Show,
        ResetColor,
        DisableFocusChange,
        DisableMouseCapture,
        DisableBracketedPaste,
        LeaveAlternateScreen
    );
    #[cfg(windows)]
    {
        restore_win32_input_mode();
        flush_win32_input_buffer();
    }
}

struct TerminalRestoreGuard;

impl Drop for TerminalRestoreGuard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

fn main() -> io::Result<()> {
    updater::cleanup_old_binary();
    const MIN_FRAME_INTERVAL: Duration = Duration::from_nanos(8_333_333);
    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        restore_terminal();
        original_hook(panic_info);
    }));

    enable_raw_mode()?;
    let _restore_guard = TerminalRestoreGuard;
    #[cfg(windows)]
    setup_win32_console();
    let mut stdout = io::stdout();
    execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste,
        EnableFocusChange
    )?;
    if TerminalCaps::detect().supports_kitty_keyboard {
        let _ = execute!(
            stdout,
            PushKeyboardEnhancementFlags(
                KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                    | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
            )
        );
    }

    let (init_tw, init_th) = crossterm::terminal::size().unwrap_or((80, 24));
    let mut app = AppState::new(init_tw, init_th);
    let mut hitmap = HitMap::default();
    let mut prev_buf: Option<Buffer> = None;
    let mut needs_redraw = true;
    let mut last_frame_at: Option<Instant> = None;
    let mut last_edge_scroll_at = Instant::now();
    let mut last_cursor_bar: Option<bool> = None;
    let mut win_csi_u = WinCsiUSeq::new();

    loop {
        if app.tick() {
            needs_redraw = true;
        }

        for expired in win_csi_u.take_expired() {
            app.handle_key(expired, hitmap.visible_rows, hitmap.dropdown_visible_rows);
            needs_redraw = true;
        }

        app.title_dirty = false;

        let frame_ready = last_frame_at.is_none_or(|t| t.elapsed() >= MIN_FRAME_INTERVAL);
        if needs_redraw && frame_ready {
            let (tw, th) = crossterm::terminal::size().unwrap_or((80, 24));
            app.sync_term_size(tw, th);
            app.refresh_term_max_sb();
            let term_area = Rect::new(0, 0, tw, th);
            let full_buf = ui::render_screen(term_area, &app, &mut hitmap);
            let mut out = io::stdout();
            let _ = queue!(out, BeginSynchronizedUpdate);
            flush_box_buffer(&mut out, &full_buf, prev_buf.as_ref())?;
            prev_buf = Some(full_buf);
            if app.focus_terminal
                && app.term_parser.screen().scrollback() == 0
                && !app.term_parser.screen().hide_cursor()
            {
                let (cy, cx) = app.term_parser.screen().cursor_position();
                if cy < hitmap.term_area.height && cx < hitmap.term_area.width {
                    if last_cursor_bar != Some(false) {
                        let _ = queue!(out, SetCursorStyle::DefaultUserShape);
                        last_cursor_bar = Some(false);
                    }
                    let _ = queue!(
                        out,
                        MoveTo(hitmap.term_area.x + cx, hitmap.term_area.y + cy),
                        Show
                    );
                } else {
                    let _ = queue!(out, Hide);
                }
            } else if let Some((cx, cy)) = hitmap.input_cursor_pos {
                if last_cursor_bar != Some(true) {
                    let _ = queue!(out, SetCursorStyle::SteadyBar);
                    last_cursor_bar = Some(true);
                }
                let _ = queue!(out, MoveTo(cx, cy), Show);
            } else {
                let _ = queue!(out, Hide);
            }
            let _ = queue!(out, EndSynchronizedUpdate);
            let _ = out.flush();
            last_frame_at = Some(Instant::now());
            needs_redraw = false;
        }

        if app.should_quit {
            break;
        }

        if app.selecting_terminal && last_edge_scroll_at.elapsed() >= Duration::from_millis(50) {
            if app.tick_term_edge_scroll(&hitmap) {
                needs_redraw = true;
            }
            last_edge_scroll_at = Instant::now();
        }

        let poll_timeout = if needs_redraw {
            last_frame_at
                .map(|t| MIN_FRAME_INTERVAL.saturating_sub(t.elapsed()))
                .unwrap_or(Duration::ZERO)
                .min(Duration::from_millis(16))
        } else {
            Duration::from_millis(16)
        };
        if event::poll(poll_timeout)? {
            let mut batch = vec![event::read()?];
            while event::poll(Duration::ZERO)? {
                batch.push(event::read()?);
            }
            let mut pending_drag: Option<MouseEvent> = None;
            let flush_drag =
                |drag: &mut Option<MouseEvent>, app: &mut AppState, hm: &HitMap, redraw: &mut bool| {
                    if let Some(m) = drag.take() {
                        app.handle_mouse(m, hm);
                        *redraw = true;
                    }
                };
            for ev in batch {
                match ev {
                    Event::Mouse(mouse)
                        if matches!(mouse.kind, MouseEventKind::Moved | MouseEventKind::Drag(MouseButton::Left)) =>
                    {
                        if matches!(mouse.kind, MouseEventKind::Drag(_)) {
                            pending_drag = Some(mouse);
                        } else if pending_drag.is_none() {
                            let prev_pressed = app.pressed_btn;
                            app.handle_mouse(mouse, &hitmap);
                            if app.pressed_btn != prev_pressed {
                                needs_redraw = true;
                            }
                        }
                    }
                    Event::Key(key)
                        if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) =>
                    {
                        flush_drag(&mut pending_drag, &mut app, &hitmap, &mut needs_redraw);
                        for k in win_csi_u.feed(key) {
                            app.handle_key(k, hitmap.visible_rows, hitmap.dropdown_visible_rows);
                            hitmap.input_line_ranges.clear();
                            needs_redraw = true;
                        }
                    }
                    Event::Mouse(mouse) => {
                        flush_drag(&mut pending_drag, &mut app, &hitmap, &mut needs_redraw);
                        app.handle_mouse(mouse, &hitmap);
                        needs_redraw = true;
                    }
                    Event::Paste(text) => {
                        flush_drag(&mut pending_drag, &mut app, &hitmap, &mut needs_redraw);
                        app.handle_paste(text);
                        hitmap.input_line_ranges.clear();
                        needs_redraw = true;
                    }
                    Event::Resize(_, _) | Event::FocusGained => {
                        pending_drag = None;
                        prev_buf = None;
                        needs_redraw = true;
                    }
                    Event::FocusLost => {
                        pending_drag = None;
                        app.selecting_terminal = false;
                        app.term_sel_drag_pos = None;
                        app.selecting_input = false;
                        app.resizing_input_box = false;
                        app.dragging_scrollbar = None;
                        app.pressed_btn = None;
                        app.press_origin_btn = None;
                        app.paste_burst_pending_search = false;
                        app.last_input_char_at = None;
                    }
                    _ => {}
                }
            }
            flush_drag(&mut pending_drag, &mut app, &hitmap, &mut needs_redraw);
        }
    }

    app.save_config();
    restore_terminal();
    Ok(())
}

fn xterm_mod_param(modifiers: KeyModifiers) -> Option<u8> {
    let mut bits = 0u8;
    if modifiers.contains(KeyModifiers::SHIFT) {
        bits |= 1;
    }
    if modifiers.contains(KeyModifiers::ALT) {
        bits |= 2;
    }
    if modifiers.contains(KeyModifiers::CONTROL) {
        bits |= 4;
    }
    (bits > 0).then_some(1 + bits)
}

fn encode_csi_or_ss3(app_cursor: bool, final_byte: char, modifiers: KeyModifiers) -> Vec<u8> {
    if let Some(m) = xterm_mod_param(modifiers) {
        format!("\x1b[1;{m}{final_byte}").into_bytes()
    } else if app_cursor {
        format!("\x1bO{final_byte}").into_bytes()
    } else {
        format!("\x1b[{final_byte}").into_bytes()
    }
}

fn encode_tilde_key(code: u8, modifiers: KeyModifiers) -> Vec<u8> {
    if let Some(m) = xterm_mod_param(modifiers) {
        format!("\x1b[{code};{m}~").into_bytes()
    } else {
        format!("\x1b[{code}~").into_bytes()
    }
}

fn encode_ctrl_char(c: char) -> Option<u8> {
    let lower = c.to_ascii_lowercase();
    if lower.is_ascii_lowercase() {
        return Some((lower as u8) - b'a' + 1);
    }
    match c {
        ' ' | '@' | '2' => Some(0x00),
        '[' | '3' => Some(0x1B),
        '\\' | '4' => Some(0x1C),
        ']' | '5' => Some(0x1D),
        '^' | '6' => Some(0x1E),
        '_' | '/' | '7' => Some(0x1F),
        '8' => Some(0x7F),
        _ => None,
    }
}

fn encode_backspace(modifiers: KeyModifiers) -> Vec<u8> {
    let ch = if modifiers.contains(KeyModifiers::CONTROL) {
        0x08
    } else {
        0x7F
    };
    if modifiers.contains(KeyModifiers::ALT) {
        vec![0x1B, ch]
    } else {
        vec![ch]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_history_search_finds_scrollback_matches() {
        let mut app = AppState::new(80, 24);
        for i in 0..30 {
            app.feed_terminal(format!("line {i}: kernel OK\r\n").as_bytes());
        }
        app.feed_terminal(b"line 30: ERROR panic here\r\n");
        app.search_open = true;
        app.pre_input_buf = "error".to_string();
        app.recompute_search();
        assert_eq!(app.search_matches.len(), 1);
        assert_eq!(app.search_idx, Some(0));
    }

    #[test]
    fn test_regex_and_case_sensitive_search() {
        let mut app = AppState::new(80, 24);
        app.feed_terminal(b"err-123 ok\r\nERR-456 warn\r\n");
        app.search_open = true;

        // Regex + case-insensitive (default)
        app.search_regex = true;
        app.pre_input_buf = r"err-\d+".to_string();
        app.recompute_search();
        assert!(!app.search_regex_err);
        assert_eq!(app.search_matches.len(), 2);

        // Regex + case-sensitive
        app.search_case_sensitive = true;
        app.recompute_search();
        assert!(!app.search_regex_err);
        assert_eq!(app.search_matches.len(), 1);

        // Invalid regex reports error without panicking
        app.pre_input_buf = "[unclosed".to_string();
        app.recompute_search();
        assert!(app.search_regex_err);
        assert!(app.search_matches.is_empty());

        // Plain-text mode treats regex metacharacters literally
        app.search_regex = false;
        app.search_case_sensitive = false;
        app.pre_input_buf = "[unclosed".to_string();
        app.recompute_search();
        assert!(!app.search_regex_err);
        assert!(app.search_matches.is_empty());
    }

    #[test]
    fn test_search_editing_ctrl_w_and_filter_mode() {
        let mut app = AppState::new(80, 24);
        app.feed_terminal(b"info: boot\r\nerror: disk full\r\ninfo: ok\r\nerror: timeout\r\n");
        app.search_open = true;
        app.search_filter = true;

        app.pre_input_insert_str("foo error_bar ");
        app.pre_input_delete_prev_word();
        assert_eq!(app.pre_input_buf, "foo ");
        app.pre_input_delete_prev_word();
        assert_eq!(app.pre_input_buf, "");

        app.pre_input_insert_str("error");
        assert_eq!(app.search_matches.len(), 2);
        assert_eq!(app.filter_lines.len(), 2);
        assert!(app.filter_lines[0].text.contains("disk full"));
        assert!(app.filter_lines[1].text.contains("timeout"));

        app.pre_input_clear();
        assert!(app.pre_input_buf.is_empty());
        assert!(app.filter_lines.is_empty());
    }

    #[test]
    fn test_pre_input_editing_and_selection() {
        let mut app = AppState::new(80, 24);
        app.pre_input_insert_str("hello world");
        assert_eq!(app.pre_input_cursor, 11);

        // Ctrl+W deletes previous word
        app.pre_input_delete_prev_word();
        assert_eq!(app.pre_input_buf, "hello ");

        // Move cursor left and insert
        app.pre_input_move_cursor(5, false);
        app.pre_input_insert_str(",");
        assert_eq!(app.pre_input_buf, "hello, ");
        assert_eq!(app.pre_input_cursor, 6);

        // Select range with Shift+Home and replace by typing
        app.pre_input_move_cursor(0, true);
        assert_eq!(app.pre_input_selection(), Some((0, 6)));
        app.pre_input_insert_str("hi");
        assert_eq!(app.pre_input_buf, "hi ");
        assert_eq!(app.pre_input_selection(), None);

        // Ctrl+U clears
        app.pre_input_clear();
        assert!(app.pre_input_buf.is_empty());
        assert_eq!(app.pre_input_cursor, 0);
    }

    #[test]
    fn test_terminal_scroll_selection_and_extract() {
        let mut app = AppState::new(80, 24);
        let (rows_nz, cols_nz) = app.term_parser.screen().size();
        let rows = rows_nz.get();
        let cols = cols_nz.get();
        for i in 0..40 {
            app.feed_terminal(format!("row-{i:02}\r\n").as_bytes());
        }
        let hitmap = HitMap {
            term_area: ratatui::layout::Rect::new(0, 2, cols, rows),
            ..Default::default()
        };

        // Start selection near top of live screen (visible row 1 -> live_r = 1)
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 0,
                row: 3,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        assert!(app.selecting_terminal);

        // Drag above top edge of term_area: should scroll up into scrollback and extend selection
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Drag(MouseButton::Left),
                column: 5,
                row: 1,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        assert!(app.term_parser.screen().scrollback() > 0);
        let sel = app.term_sel.expect("selection should exist after drag");
        assert!(sel.1 .1 < 0, "drag above top should reach scrollback rows");

        // Scroll wheel up while selecting should extend selection further into history
        let prev_sb = app.term_parser.screen().scrollback();
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::ScrollUp,
                column: 5,
                row: 2,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        assert_eq!(app.term_parser.screen().scrollback(), prev_sb + 3);
        let sel_after_wheel = app.term_sel.expect("selection after wheel");
        assert!(sel_after_wheel.1 .1 < sel.1 .1);

        // Extract text across scrollback + live screen and verify scrollback position is preserved
        let sb_before_extract = app.term_parser.screen().scrollback();
        let extracted = ui::extract_selection_text(app.term_parser.screen_mut(), sel_after_wheel);
        assert_eq!(app.term_parser.screen().scrollback(), sb_before_extract);
        assert!(extracted.contains("row-"));
        assert!(extracted.lines().count() > 1);

        // Dragging down to the bottom visible row while scrolled up should auto-scroll down
        let sb_before_down_drag = app.term_parser.screen().scrollback();
        let bottom_row = hitmap.term_area.y + hitmap.term_area.height - 1;
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Drag(MouseButton::Left),
                column: 5,
                row: bottom_row,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        assert!(app.term_parser.screen().scrollback() < sb_before_down_drag);
    }

    #[test]
    fn test_soft_wrap_copy_and_word_drag() {
        let mut app = AppState::new(10, 6);
        let (_rows_nz, cols_nz) = app.term_parser.screen().size();
        let cols = cols_nz.get();
        let long_line = "ABCDEFGHIJKLMNO";
        app.feed_terminal(format!("{long_line}\r\nsecond\r\n").as_bytes());
        let extracted = ui::extract_selection_text(
            app.term_parser.screen_mut(),
            ((0, 0), (cols - 1, 2)),
        );
        assert_eq!(extracted, format!("{long_line}\r\nsecond"));

        // Double-click then drag across words on a line
        let mut app2 = AppState::new(80, 24);
        let r2 = app2.term_parser.screen().size().0.get();
        app2.feed_terminal(b"alpha beta gamma\r\n");
        let mut hitmap = HitMap::default();
        hitmap.term_area = ratatui::layout::Rect::new(0, 0, 40, r2);
        app2.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 1,
                row: 0,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        app2.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Up(MouseButton::Left),
                column: 1,
                row: 0,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        app2.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 1,
                row: 0,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        app2.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Drag(MouseButton::Left),
                column: 7,
                row: 0,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        let sel = app2.term_sel.expect("word drag selection");
        let text = ui::extract_selection_text(app2.term_parser.screen_mut(), sel);
        assert_eq!(text, "alpha beta");
    }

    #[test]
    fn test_scrollback_preserved_on_new_data_and_snaps_on_input() {
        let mut app = AppState::new(80, 24);
        let (rows_nz, cols_nz) = app.term_parser.screen().size();
        let rows = rows_nz.get();
        let cols = cols_nz.get();
        for i in 0..40 {
            app.feed_terminal(format!("line-{i:02}\r\n").as_bytes());
        }
        assert_eq!(app.term_parser.screen().scrollback(), 0);

        let hitmap = HitMap {
            term_area: ratatui::layout::Rect::new(0, 2, cols, rows),
            ..Default::default()
        };

        // Scroll up with mouse wheel
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::ScrollUp,
                column: 5,
                row: 5,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        let sb_before = app.term_parser.screen().scrollback();
        assert_eq!(sb_before, 3);
        let top_row_before = app.term_parser.screen().contents().lines().next().unwrap_or("").to_string();

        // Receiving new data while scrolled up must not reset scrollback to 0,
        // and should keep the visible viewport pinned to the same content.
        for i in 40..45 {
            app.feed_terminal(format!("line-{i:02}\r\n").as_bytes());
        }
        assert_eq!(app.term_parser.screen().scrollback(), sb_before + 5);
        let top_row_after = app.term_parser.screen().contents().lines().next().unwrap_or("").to_string();
        assert_eq!(top_row_after, top_row_before);

        // Typing in terminal mode snaps back to bottom (Windows Terminal snapOnInput)
        // and clears any active terminal selection
        app.term_sel = Some(((0, 0), (4, 0)));
        app.focus_terminal = true;
        app.handle_key(
            crossterm::event::KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE),
            rows as usize,
            10,
        );
        assert_eq!(app.term_parser.screen().scrollback(), 0);
        assert!(app.term_sel.is_none());

        // When already at bottom, new data keeps scrollback at 0
        app.feed_terminal(b"line-45\r\n");
        assert_eq!(app.term_parser.screen().scrollback(), 0);

        // Ctrl+Shift+Home jumps to top of scrollback, Ctrl+Shift+End jumps to bottom
        app.handle_key(
            crossterm::event::KeyEvent::new(
                KeyCode::Home,
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ),
            rows as usize,
            10,
        );
        assert!(app.term_parser.screen().scrollback() > 0);
        app.handle_key(
            crossterm::event::KeyEvent::new(
                KeyCode::End,
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ),
            rows as usize,
            10,
        );
        assert_eq!(app.term_parser.screen().scrollback(), 0);
    }

    #[test]
    fn test_xterm_key_encoding_and_ctrl_chars() {
        assert_eq!(encode_csi_or_ss3(false, 'C', KeyModifiers::NONE), b"\x1b[C");
        assert_eq!(encode_csi_or_ss3(true, 'C', KeyModifiers::NONE), b"\x1bOC");
        assert_eq!(
            encode_csi_or_ss3(false, 'C', KeyModifiers::CONTROL),
            b"\x1b[1;5C"
        );
        assert_eq!(
            encode_csi_or_ss3(true, 'P', KeyModifiers::ALT | KeyModifiers::SHIFT),
            b"\x1b[1;4P"
        );
        assert_eq!(encode_tilde_key(5, KeyModifiers::NONE), b"\x1b[5~");
        assert_eq!(encode_tilde_key(3, KeyModifiers::CONTROL), b"\x1b[3;5~");
        assert_eq!(encode_ctrl_char(' '), Some(0x00));
        assert_eq!(encode_ctrl_char('c'), Some(0x03));
        assert_eq!(encode_ctrl_char(']'), Some(0x1D));
        assert_eq!(encode_ctrl_char('/'), Some(0x1F));
        assert_eq!(encode_backspace(KeyModifiers::NONE), b"\x7f");
        assert_eq!(encode_backspace(KeyModifiers::CONTROL), b"\x08");
        assert_eq!(encode_backspace(KeyModifiers::ALT), b"\x1b\x7f");
        assert_eq!(
            encode_backspace(KeyModifiers::CONTROL | KeyModifiers::ALT),
            b"\x1b\x08"
        );
    }

    #[test]
    fn test_terminal_scrollbar_render_drag_and_wheel() {
        let mut app = AppState::new(80, 24);
        app.sync_term_size(80, 24);
        for i in 0..80 {
            app.feed_terminal(format!("line-{i:03}\r\n").as_bytes());
        }
        app.refresh_term_max_sb();
        assert!(app.term_max_sb > 0);

        let mut hitmap = HitMap::default();
        let buf = ui::render_screen(Rect::new(0, 0, 80, 24), &app, &mut hitmap);
        assert_eq!(hitmap.term_area.width, 79);
        let sb = hitmap.term_sb.expect("terminal scrollbar should be active");
        assert_eq!(sb.rect.x, 79);
        assert_eq!(sb.rect.width, 1);
        assert_eq!(sb.max_scroll, app.term_max_sb);
        assert_eq!(buf[(sb.rect.x, sb.rect.y)].symbol(), "▲");
        assert_eq!(
            buf[(sb.rect.x, sb.rect.y + sb.rect.height - 1)].symbol(),
            "▼"
        );

        // Click top arrow (▲) -> steps scrollback up by 1 line
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: sb.rect.x,
                row: sb.rect.y,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        assert_eq!(app.dragging_scrollbar, None);
        assert_eq!(app.term_parser.screen().scrollback(), 1);

        // Click bottom arrow (▼) -> steps scrollback down by 1 line back to 0
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: sb.rect.x,
                row: sb.rect.y + sb.rect.height - 1,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        assert_eq!(app.term_parser.screen().scrollback(), 0);

        // Click top of track -> scrolls to oldest history (max_scroll)
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: sb.rect.x,
                row: sb.rect.y + 1,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        assert_eq!(app.dragging_scrollbar, Some(ScrollbarTarget::Terminal));
        assert_eq!(app.term_parser.screen().scrollback(), sb.max_scroll);

        // Drag to bottom of track -> returns to live bottom (0)
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Drag(MouseButton::Left),
                column: sb.rect.x,
                row: sb.rect.y + sb.rect.height - 2,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        assert_eq!(app.term_parser.screen().scrollback(), 0);

        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Up(MouseButton::Left),
                column: sb.rect.x,
                row: sb.rect.y + sb.rect.height - 2,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        assert_eq!(app.dragging_scrollbar, None);

        // Mouse wheel over scrollbar column should also scroll the terminal
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::ScrollUp,
                column: sb.rect.x,
                row: sb.rect.y + 1,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        assert_eq!(app.term_parser.screen().scrollback(), 3);

        // Dragging terminal scrollbar must still work when collapsed (no settings, no input box)
        app.in_settings = false;
        app.show_input_box = false;
        assert!(app.is_collapsed());
        app.sync_term_size(80, 24);
        app.refresh_term_max_sb();
        let mut collapsed_hitmap = HitMap::default();
        let _ = ui::render_screen(Rect::new(0, 0, 80, 24), &app, &mut collapsed_hitmap);
        let csb = collapsed_hitmap
            .term_sb
            .expect("terminal scrollbar should be active when collapsed");
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: csb.rect.x,
                row: csb.rect.y + 1,
                modifiers: KeyModifiers::NONE,
            },
            &collapsed_hitmap,
        );
        assert_eq!(app.dragging_scrollbar, Some(ScrollbarTarget::Terminal));
        assert_eq!(app.term_parser.screen().scrollback(), csb.max_scroll);
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Drag(MouseButton::Left),
                column: csb.rect.x,
                row: csb.rect.y + csb.rect.height - 2,
                modifiers: KeyModifiers::NONE,
            },
            &collapsed_hitmap,
        );
        assert_eq!(app.dragging_scrollbar, Some(ScrollbarTarget::Terminal));
        assert_eq!(app.term_parser.screen().scrollback(), 0);
    }

    #[test]
    fn test_selection_locks_viewport_on_new_data() {
        let mut app = AppState::new(80, 24);
        app.sync_term_size(80, 24);
        for i in 0..30 {
            app.feed_terminal(format!("msg-{i:02}\r\n").as_bytes());
        }
        assert_eq!(app.term_parser.screen().scrollback(), 0);

        let mut hitmap = HitMap::default();
        let _buf = ui::render_screen(Rect::new(0, 0, 80, 24), &app, &mut hitmap);

        // Select text while at the live bottom (scrollback == 0)
        let row = hitmap.term_area.y + 1;
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 0,
                row,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Drag(MouseButton::Left),
                column: 5,
                row,
                modifiers: KeyModifiers::NONE,
            },
            &hitmap,
        );
        let top_before = app
            .term_parser
            .screen()
            .contents()
            .lines()
            .next()
            .unwrap_or("")
            .to_string();
        let sel_before = app.term_sel.expect("selection should be active");
        let extracted_before = ui::extract_selection_text(app.term_parser.screen_mut(), sel_before);

        // Incoming data arrives while selection is active: viewport should stay pinned
        for i in 30..36 {
            app.feed_terminal(format!("msg-{i:02}\r\n").as_bytes());
        }
        assert_eq!(app.term_parser.screen().scrollback(), 6);
        let top_after = app
            .term_parser
            .screen()
            .contents()
            .lines()
            .next()
            .unwrap_or("")
            .to_string();
        assert_eq!(top_after, top_before);

        let sel_after = app.term_sel.expect("selection should remain active");
        let extracted_after = ui::extract_selection_text(app.term_parser.screen_mut(), sel_after);
        assert_eq!(extracted_after, extracted_before);
    }
}
