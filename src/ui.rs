use std::sync::OnceLock;

use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Widget};
use unicode_width::UnicodeWidthStr;

use crate::AppState;
use crate::i18n::Tr;
use crate::network::NetProtocol;

struct ThemePalette {
    box_bg: Color,
    menu_bg: Color,
    border: Color,
    focus_bg: Color,
    edit_bg: Color,
    btn_bg: Color,
    btn_pressed_bg: Color,
    btn_pressed_fg: Color,
    sel_bg: Color,
    sel_fg: Color,
    term_bg: Color,
    term_fg: Color,
    text_fg: Color,
    dim_fg: Color,
    accent: Color,
    danger_fg: Color,
    warn_fg: Color,
    match_active_bg: Color,
    match_active_fg: Color,
    match_bg: Color,
    match_fg: Color,
}

// VS Code Dark Modern (dark_modern.json)
const PAL_VSCODE_DARK_MODERN: ThemePalette = ThemePalette {
    box_bg: Color::Rgb(24, 24, 24),
    menu_bg: Color::Rgb(31, 31, 31),
    border: Color::Rgb(60, 60, 60),
    focus_bg: Color::Rgb(55, 55, 61),
    edit_bg: Color::Rgb(62, 54, 38),
    btn_bg: Color::Rgb(43, 43, 43),
    btn_pressed_bg: Color::Rgb(28, 28, 30),
    btn_pressed_fg: Color::Rgb(154, 154, 154),
    sel_bg: Color::Rgb(0, 120, 212),
    sel_fg: Color::Rgb(255, 255, 255),
    term_bg: Color::Reset,
    term_fg: Color::Reset,
    text_fg: Color::Rgb(204, 204, 204),
    dim_fg: Color::Rgb(140, 140, 140),
    accent: Color::Rgb(79, 193, 255),
    danger_fg: Color::Rgb(241, 76, 76),
    warn_fg: Color::Rgb(204, 167, 0),
    match_active_bg: Color::Rgb(158, 106, 3),
    match_active_fg: Color::Rgb(255, 255, 255),
    match_bg: Color::Rgb(81, 61, 34),
    match_fg: Color::Rgb(204, 204, 204),
};

fn quantize_rgb_to_xterm256(r: u8, g: u8, b: u8) -> u8 {
    if r == g && g == b {
        if r < 8 {
            return 16;
        }
        if r > 248 {
            return 231;
        }
        return (((r as u16 - 8) * 24) / 247) as u8 + 232;
    }
    let to_cube = |v: u8| -> u8 {
        if v < 48 {
            0
        } else if v < 115 {
            1
        } else {
            (v - 35) / 40
        }
    };
    let rc = to_cube(r);
    let gc = to_cube(g);
    let bc = to_cube(b);
    16 + 36 * rc + 6 * gc + bc
}

fn is_256_color_only() -> bool {
    let colorterm = std::env::var("COLORTERM").unwrap_or_default();
    if colorterm.eq_ignore_ascii_case("truecolor") || colorterm.eq_ignore_ascii_case("24bit") {
        return false;
    }
    if std::env::var_os("WT_SESSION").is_some() {
        return false;
    }
    let term = std::env::var("TERM").unwrap_or_default();
    term.contains("256color") || std::env::var_os("SSH_TTY").is_some()
}

fn adapt_color(c: Color, use_256: bool) -> Color {
    match c {
        Color::Rgb(r, g, b) if use_256 => Color::Indexed(quantize_rgb_to_xterm256(r, g, b)),
        other => other,
    }
}

fn active_palette() -> &'static ThemePalette {
    static CACHE: OnceLock<ThemePalette> = OnceLock::new();
    CACHE.get_or_init(|| {
        let base = PAL_VSCODE_DARK_MODERN;
        let use_256 = is_256_color_only();
        ThemePalette {
            box_bg: adapt_color(base.box_bg, use_256),
            menu_bg: adapt_color(base.menu_bg, use_256),
            border: adapt_color(base.border, use_256),
            focus_bg: adapt_color(base.focus_bg, use_256),
            edit_bg: adapt_color(base.edit_bg, use_256),
            btn_bg: adapt_color(base.btn_bg, use_256),
            btn_pressed_bg: adapt_color(base.btn_pressed_bg, use_256),
            btn_pressed_fg: adapt_color(base.btn_pressed_fg, use_256),
            sel_bg: adapt_color(base.sel_bg, use_256),
            sel_fg: adapt_color(base.sel_fg, use_256),
            term_bg: adapt_color(base.term_bg, use_256),
            term_fg: adapt_color(base.term_fg, use_256),
            text_fg: adapt_color(base.text_fg, use_256),
            dim_fg: adapt_color(base.dim_fg, use_256),
            accent: adapt_color(base.accent, use_256),
            danger_fg: adapt_color(base.danger_fg, use_256),
            warn_fg: adapt_color(base.warn_fg, use_256),
            match_active_bg: adapt_color(base.match_active_bg, use_256),
            match_active_fg: adapt_color(base.match_active_fg, use_256),
            match_bg: adapt_color(base.match_bg, use_256),
            match_fg: adapt_color(base.match_fg, use_256),
        }
    })
}

fn vt_color_to_rt(c: vt100::Color) -> Color {
    match c {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(i) => Color::Indexed(i),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

pub fn normalized_selection(sel: ((u16, isize), (u16, isize))) -> ((u16, isize), (u16, isize)) {
    let ((c1, r1), (c2, r2)) = sel;
    if r1 < r2 || (r1 == r2 && c1 <= c2) {
        ((c1, r1), (c2, r2))
    } else {
        ((c2, r2), (c1, r1))
    }
}

fn is_cell_selected(col: u16, row: isize, sel: ((u16, isize), (u16, isize))) -> bool {
    let ((sc, sr), (ec, er)) = normalized_selection(sel);
    if row < sr || row > er {
        return false;
    }
    if sr == er {
        col >= sc && col <= ec
    } else if row == sr {
        col >= sc
    } else if row == er {
        col <= ec
    } else {
        true
    }
}

pub fn extract_selection_text(
    screen: &mut vt100::Screen,
    sel: ((u16, isize), (u16, isize)),
) -> String {
    let (rows_nz, cols_nz) = screen.size();
    let rows = rows_nz.get();
    let cols = cols_nz.get();
    let ((sc, sr), (ec, er)) = normalized_selection(sel);
    let max_row = rows.saturating_sub(1) as isize;
    let max_col = cols.saturating_sub(1);

    let orig_sb = screen.scrollback();
    screen.set_scrollback(usize::MAX);
    let max_sb = screen.scrollback();
    screen.set_scrollback(orig_sb);

    let min_row = -(max_sb as isize);
    let sr = sr.clamp(min_row, max_row);
    let er = er.clamp(min_row, max_row);

    let mut out = String::new();
    for live_r in sr..=er {
        let cur_sb = screen.scrollback() as isize;
        let vis_r_isize = live_r + cur_sb;
        if vis_r_isize < 0 || vis_r_isize >= rows as isize {
            if live_r < 0 {
                screen.set_scrollback((-live_r) as usize);
            } else {
                screen.set_scrollback(0);
            }
        }
        let vis_r = (live_r + screen.scrollback() as isize).clamp(0, max_row) as u16;
        let start_c = if live_r == sr { sc.min(max_col) } else { 0 };
        let end_c = if live_r == er { ec.min(max_col) } else { max_col };
        let mut line = String::new();
        for c in start_c..=end_c {
            if let Some(cell) = screen.cell(vis_r, c) {
                if cell.is_wide_continuation() {
                    continue;
                }
                let text = cell.contents();
                if text.is_empty() {
                    line.push(' ');
                } else {
                    line.push_str(text);
                }
            } else {
                line.push(' ');
            }
        }
        let wrapped = live_r < er && end_c == max_col && screen.row_wrapped(vis_r);
        if wrapped {
            out.push_str(&line);
        } else {
            out.push_str(line.trim_end());
            if live_r < er {
                out.push_str("\r\n");
            }
        }
    }
    screen.set_scrollback(orig_sb);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchMatch {
    pub abs_row: usize,
    pub col_start: u16,
    pub col_end: u16,
}

#[derive(Debug, Clone)]
pub struct FilterLine {
    pub text: String,
    pub first_match_idx: usize,
    pub matches: Vec<(u16, u16)>,
}

pub fn render_terminal_pane(area: Rect, app: &AppState, buf: &mut Buffer) {
    let pal = active_palette();
    if app.search_open && app.search_filter && !app.pre_input_buf.is_empty() {
        let total = app.filter_lines.len();
        let h = area.height as usize;
        let max_scroll = total.saturating_sub(h);
        let scroll = app.filter_scroll.min(max_scroll);
        let end = total.saturating_sub(scroll);
        let start = end.saturating_sub(h);
        let visible = &app.filter_lines[start..end];
        if visible.is_empty() {
            let msg = if app.search_regex && app.search_regex_err {
                "正则表达式语法有误"
            } else {
                "无匹配日志行"
            };
            let y = area.y;
            for (i, ch) in msg.chars().enumerate() {
                let x = area.x + (i as u16) * 2;
                if x < area.x + area.width {
                    let mut tmp = [0u8; 4];
                    buf[(x, y)]
                        .set_symbol(ch.encode_utf8(&mut tmp))
                        .set_style(Style::default().fg(Color::DarkGray));
                }
            }
            return;
        }
        for (r, fl) in visible.iter().enumerate() {
            let y = area.y + r as u16;
            let mut col: u16 = 0;
            for ch in fl.text.chars() {
                if col >= area.width {
                    break;
                }
                let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) as u16;
                if cw == 0 {
                    continue;
                }
                let hit = fl
                    .matches
                    .iter()
                    .enumerate()
                    .find(|(_, (cs, ce))| col >= *cs && col <= *ce)
                    .map(|(off, _)| fl.first_match_idx + off);
                let style = if let Some(idx) = hit {
                    if app.search_idx == Some(idx) {
                        Style::default()
                            .fg(pal.match_active_fg)
                            .bg(pal.match_active_bg)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(pal.match_fg).bg(pal.match_bg)
                    }
                } else {
                    Style::default().fg(pal.term_fg).bg(pal.term_bg)
                };
                let mut tmp = [0u8; 4];
                buf[(area.x + col, y)]
                    .set_symbol(ch.encode_utf8(&mut tmp))
                    .set_style(style);
                if cw == 2 && col + 1 < area.width {
                    buf[(area.x + col + 1, y)].set_style(style);
                }
                col = col.saturating_add(cw.max(1));
            }
        }
        return;
    }

    let screen = app.term_parser.screen();
    let cur_sb = screen.scrollback();
    let base_abs_row = app.search_max_sb.saturating_sub(cur_sb);
    for r in 0..area.height {
        let abs_r = base_abs_row + r as usize;
        let live_r = r as isize - cur_sb as isize;
        let (row_match_start, row_match_end) = if app.search_open && !app.search_matches.is_empty() {
            let start = app.search_matches.partition_point(|m| m.abs_row < abs_r);
            let end = start + app.search_matches[start..].partition_point(|m| m.abs_row == abs_r);
            (start, end)
        } else {
            (0, 0)
        };
        let row_matches = &app.search_matches[row_match_start..row_match_end];
        for c in 0..area.width {
            let Some(vt_cell) = screen.cell(r, c) else {
                continue;
            };
            let selected = app
                .term_sel
                .is_some_and(|sel| is_cell_selected(c, live_r, sel));
            let search_hit = if !row_matches.is_empty() {
                row_matches
                    .iter()
                    .enumerate()
                    .find(|(_, m)| c >= m.col_start && c <= m.col_end)
                    .map(|(offset, _)| row_match_start + offset)
            } else {
                None
            };
            let style = if !selected && let Some(idx) = search_hit {
                if app.search_idx == Some(idx) {
                    Style::default()
                        .fg(pal.match_active_fg)
                        .bg(pal.match_active_bg)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(pal.match_fg).bg(pal.match_bg)
                }
            } else {
                let mut fg = vt_color_to_rt(vt_cell.fgcolor());
                let mut bg = vt_color_to_rt(vt_cell.bgcolor());
                if fg == Color::Reset {
                    fg = pal.term_fg;
                }
                if bg == Color::Reset {
                    bg = pal.term_bg;
                }
                let mut st = Style::default().fg(fg).bg(bg);
                if vt_cell.bold() {
                    st = st.add_modifier(Modifier::BOLD);
                }
                if vt_cell.italic() {
                    st = st.add_modifier(Modifier::ITALIC);
                }
                if vt_cell.underline() {
                    st = st.add_modifier(Modifier::UNDERLINED);
                }
                if vt_cell.inverse() ^ selected {
                    st = st.add_modifier(Modifier::REVERSED);
                }
                st
            };
            let dst = &mut buf[(area.x + c, area.y + r)];
            if vt_cell.is_wide_continuation() {
                dst.set_style(style);
            } else {
                let txt = vt_cell.contents();
                dst.set_symbol(if txt.is_empty() { " " } else { txt });
                dst.set_style(style);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Connection,
    Advanced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingItem {
    TransportMode,
    SerialPort,
    BaudRate,
    DataBits,
    Parity,
    StopBits,
    FlowControl,
    NetProtocol,
    NetRole,
    NetHost,
    NetPort,
    NetLocalPort,
    NetBroadcast,
    NetMulticast,
    NetIdleTimeout,
    SshUser,
    SshPassword,
    SshKeyPath,
    Charset,
    Newline,
    Timestamp,
    Echo,
    AutoReconnect,
    ShowInputBox,
    SaveToFile,
    RepeatSend,
    ScrollbackLines,
    FileTransfer,
    IntegrateWindowsTerminal,
    IntegrateVsCode,
    Language,
    CheckUpdate,
    ConnectToggle,
}

impl SettingItem {
    pub fn has_dropdown(self) -> bool {
        matches!(
            self,
            Self::TransportMode
                | Self::SerialPort
                | Self::BaudRate
                | Self::DataBits
                | Self::Parity
                | Self::StopBits
                | Self::FlowControl
                | Self::NetProtocol
                | Self::NetRole
                | Self::NetIdleTimeout
                | Self::Charset
                | Self::Newline
                | Self::FileTransfer
                | Self::Language
        )
    }

    pub fn is_toggle(self) -> bool {
        matches!(
            self,
            Self::NetBroadcast
                | Self::Timestamp
                | Self::Echo
                | Self::AutoReconnect
                | Self::ShowInputBox
                | Self::SaveToFile
                | Self::IntegrateWindowsTerminal
                | Self::IntegrateVsCode
                | Self::CheckUpdate
        )
    }

    pub fn scroll_items_for(tab: SettingsTab, is_network: bool, net_proto: NetProtocol) -> Vec<Self> {
        match tab {
            SettingsTab::Connection => {
                let mut items = vec![Self::TransportMode];
                if is_network {
                    items.push(Self::NetProtocol);
                    if matches!(
                        net_proto,
                        NetProtocol::TcpClient
                            | NetProtocol::TcpServer
                            | NetProtocol::UdpClient
                            | NetProtocol::UdpServer
                    ) {
                        items.push(Self::NetRole);
                    }
                    items.extend([Self::NetHost, Self::NetPort]);
                    match net_proto {
                        NetProtocol::TcpClient
                        | NetProtocol::Telnet
                        | NetProtocol::WebSocket => {}
                        NetProtocol::Ssh => {
                            items.extend([Self::SshUser, Self::SshPassword, Self::SshKeyPath]);
                        }
                        NetProtocol::TcpServer => {
                            items.push(Self::NetIdleTimeout);
                        }
                        NetProtocol::UdpClient => {
                            items.extend([
                                Self::NetLocalPort,
                                Self::NetBroadcast,
                                Self::NetMulticast,
                            ]);
                        }
                        NetProtocol::UdpServer => {
                            items.push(Self::NetMulticast);
                        }
                    }
                } else {
                    items.extend([
                        Self::SerialPort,
                        Self::BaudRate,
                        Self::DataBits,
                        Self::Parity,
                        Self::StopBits,
                        Self::FlowControl,
                    ]);
                }
                items
            }
            SettingsTab::Advanced => {
                let mut items = vec![
                    Self::Charset,
                    Self::Newline,
                    Self::Timestamp,
                    Self::Echo,
                    Self::AutoReconnect,
                    Self::ShowInputBox,
                    Self::SaveToFile,
                    Self::RepeatSend,
                    Self::ScrollbackLines,
                    Self::FileTransfer,
                ];
                if cfg!(windows) {
                    items.push(Self::IntegrateWindowsTerminal);
                }
                items.push(Self::IntegrateVsCode);
                items.push(Self::Language);
                items.push(Self::CheckUpdate);
                items
            }
        }
    }

    pub fn list_for(tab: SettingsTab, is_network: bool, net_proto: NetProtocol) -> Vec<Self> {
        let mut items = Self::scroll_items_for(tab, is_network, net_proto);
        if tab == SettingsTab::Connection {
            items.push(Self::ConnectToggle);
        }
        items
    }
}

#[derive(Debug, Clone)]
pub struct DropdownState {
    pub item: SettingItem,
    pub selected: usize,
    pub scroll: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreInputAction {
    TabConnection,
    TabAdvanced,
    Quit,
    ClearSend,
    ClearRx,
    ToggleStatsMode,
    Send,
    Search,
    SearchRegex,
    SearchCase,
    SearchFilter,
    SearchPrev,
    SearchNext,
    CancelTransfer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PressedButton {
    PreInput(PreInputAction),
    ConnectToggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollbarTarget {
    Terminal,
    Settings,
    Input,
    Dropdown,
}

#[derive(Debug, Clone, Copy)]
pub struct ScrollbarInfo {
    pub rect: Rect,
    pub max_scroll: usize,
    pub thumb_len: usize,
}

impl ScrollbarInfo {
    pub fn scroll_for_row(&self, row: u16) -> usize {
        if self.max_scroll == 0 || self.rect.height <= 1 {
            return 0;
        }
        let (track_y, track_h) = if self.rect.height >= 3 {
            (self.rect.y + 1, self.rect.height as usize - 2)
        } else {
            (self.rect.y, self.rect.height as usize)
        };
        let track_span = track_h.saturating_sub(self.thumb_len);
        if track_span == 0 {
            return 0;
        }
        let rel = (row.saturating_sub(track_y) as usize).min(track_h - 1);
        let centered = rel.saturating_sub(self.thumb_len / 2).min(track_span);
        (centered * self.max_scroll + track_span / 2) / track_span
    }
}

#[derive(Default)]
pub struct HitMap {
    pub items: Vec<(Rect, SettingItem)>,
    pub switches: Vec<(Rect, SettingItem)>,
    pub dropdown_area: Option<Rect>,
    pub dropdown_rows: Vec<(Rect, usize)>,
    pub dropdown_visible_rows: usize,
    pub pre_input_buttons: Vec<(Rect, PreInputAction)>,
    pub pre_input_top_y: Option<u16>,
    pub settings_area: Option<Rect>,
    pub input_area: Option<Rect>,
    pub input_text_area: Option<Rect>,
    pub input_cursor_pos: Option<(u16, u16)>,
    pub input_line_ranges: Vec<(usize, usize)>,
    pub term_sb: Option<ScrollbarInfo>,
    pub settings_sb: Option<ScrollbarInfo>,
    pub input_sb: Option<ScrollbarInfo>,
    pub dropdown_sb: Option<ScrollbarInfo>,
    pub input_max_scroll: usize,
    pub term_area: Rect,
    pub box_area: Rect,
    pub visible_rows: usize,
}

impl HitMap {
    pub fn hit_test(&self, col: u16, row: u16) -> Option<SettingItem> {
        self.items
            .iter()
            .find(|(r, _)| rect_contains(*r, col, row))
            .map(|(_, item)| *item)
    }

    pub fn hit_switch(&self, col: u16, row: u16) -> Option<SettingItem> {
        self.switches
            .iter()
            .find(|(r, _)| rect_contains(*r, col, row))
            .map(|(_, item)| *item)
    }

    pub fn hit_pre_input_button(&self, col: u16, row: u16) -> Option<PreInputAction> {
        self.pre_input_buttons
            .iter()
            .find(|(r, _)| rect_contains(*r, col, row))
            .map(|(_, action)| *action)
    }

    pub fn hit_dropdown_row(&self, col: u16, row: u16) -> Option<usize> {
        self.dropdown_rows
            .iter()
            .find(|(r, _)| rect_contains(*r, col, row))
            .map(|(_, idx)| *idx)
    }

    pub fn in_dropdown(&self, col: u16, row: u16) -> bool {
        self.dropdown_area
            .is_some_and(|r| rect_contains(r, col, row))
    }

    pub fn in_settings_area(&self, col: u16, row: u16) -> bool {
        self.settings_area
            .is_some_and(|r| rect_contains(r, col, row))
    }

    pub fn in_input_area(&self, col: u16, row: u16) -> bool {
        self.input_area
            .is_some_and(|r| rect_contains(r, col, row))
    }

    pub fn in_term_area(&self, col: u16, row: u16) -> bool {
        rect_contains(self.term_area, col, row)
    }

    pub fn hit_scrollbar(&self, col: u16, row: u16) -> Option<(ScrollbarTarget, ScrollbarInfo)> {
        if let Some(sb) = self.dropdown_sb
            && rect_contains(sb.rect, col, row)
        {
            return Some((ScrollbarTarget::Dropdown, sb));
        }
        if let Some(sb) = self.settings_sb
            && rect_contains(sb.rect, col, row)
        {
            return Some((ScrollbarTarget::Settings, sb));
        }
        if let Some(sb) = self.input_sb
            && rect_contains(sb.rect, col, row)
        {
            return Some((ScrollbarTarget::Input, sb));
        }
        if let Some(sb) = self.term_sb
            && rect_contains(sb.rect, col, row)
        {
            return Some((ScrollbarTarget::Terminal, sb));
        }
        None
    }

    pub fn scrollbar_for(&self, target: ScrollbarTarget) -> Option<ScrollbarInfo> {
        match target {
            ScrollbarTarget::Terminal => self.term_sb,
            ScrollbarTarget::Settings => self.settings_sb,
            ScrollbarTarget::Input => self.input_sb,
            ScrollbarTarget::Dropdown => self.dropdown_sb,
        }
    }
}

fn format_bytes_compact(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    if n < 1024 {
        format!("{n}B")
    } else if n < 1000 * 1024 {
        format!("{:.1}KB", n as f64 / KB)
    } else if n < 1000 * 1024 * 1024 {
        format!("{:.1}MB", n as f64 / MB)
    } else {
        format!("{:.1}GB", n as f64 / GB)
    }
}

fn truncate_to_width(s: &str, max_w: usize) -> String {
    if display_width(s) <= max_w {
        return s.to_string();
    }
    if max_w == 0 {
        return String::new();
    }
    if max_w == 1 {
        return "…".to_string();
    }
    let mut out = String::new();
    let mut w = 0usize;
    let mut idx = 0usize;
    while idx < s.len() {
        let next = next_grapheme_boundary(s, idx);
        let cluster = &s[idx..next];
        let cw = display_width(cluster);
        if w + cw + 1 > max_w {
            break;
        }
        out.push_str(cluster);
        w += cw;
        idx = next;
    }
    out.push('…');
    out
}

#[allow(dead_code)]
pub(crate) fn truncate_line_to_width(line: Line<'_>, max_w: usize) -> Line<'static> {
    let total_w: usize = line.spans.iter().map(|s| display_width(&s.content)).sum();
    if total_w <= max_w {
        return Line::from(
            line.spans
                .into_iter()
                .map(|s| Span::styled(s.content.into_owned(), s.style))
                .collect::<Vec<_>>(),
        )
        .style(line.style);
    }
    if max_w == 0 {
        return Line::default().style(line.style);
    }
    if max_w == 1 {
        let style = line.spans.first().map_or(Style::default(), |s| s.style);
        return Line::from(Span::styled("…", style)).style(line.style);
    }
    let budget = max_w - 1;
    let mut used = 0usize;
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut last_style = Style::default();
    for s in line.spans {
        let st = s.style;
        last_style = st;
        let text = s.content.as_ref();
        let mut taken = String::new();
        let mut idx = 0usize;
        while idx < text.len() {
            let next = next_grapheme_boundary(text, idx);
            let cluster = &text[idx..next];
            let cw = display_width(cluster);
            if used + cw > budget {
                if !taken.is_empty() {
                    spans.push(Span::styled(taken, st));
                }
                spans.push(Span::styled("…", st));
                return Line::from(spans).style(line.style);
            }
            taken.push_str(cluster);
            used += cw;
            idx = next;
        }
        if !taken.is_empty() {
            spans.push(Span::styled(taken, st));
        }
    }
    spans.push(Span::styled("…", last_style));
    Line::from(spans).style(line.style)
}

fn slice_horizontal_viewport(s: &str, cursor_b: usize, max_w: usize) -> (String, usize) {
    if max_w == 0 {
        return (String::new(), 0);
    }
    let cursor_b = cursor_b.min(s.len());
    let mut clusters: Vec<(usize, usize, usize)> = Vec::new();
    let mut idx = 0usize;
    while idx < s.len() {
        let next = next_grapheme_boundary(s, idx);
        let cw = display_width(&s[idx..next]);
        clusters.push((idx, next, cw));
        idx = next;
    }
    let cur_pos = clusters
        .iter()
        .position(|&(start, end, _)| cursor_b >= start && cursor_b < end)
        .unwrap_or(clusters.len());
    let mut start_idx = 0usize;
    let mut w_before_cur: usize = clusters[..cur_pos].iter().map(|c| c.2).sum();
    let reserve = usize::from(cur_pos == clusters.len() && max_w > 1);
    while start_idx < cur_pos && w_before_cur + reserve > max_w {
        w_before_cur = w_before_cur.saturating_sub(clusters[start_idx].2);
        start_idx += 1;
    }
    let mut out = String::new();
    let mut used_w = 0usize;
    for &(st, en, cw) in &clusters[start_idx..] {
        if used_w + cw > max_w {
            break;
        }
        out.push_str(&s[st..en]);
        used_w += cw;
    }
    (out, w_before_cur.min(max_w))
}

fn rect_contains(r: Rect, col: u16, row: u16) -> bool {
    col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height
}

pub fn build_setting_rows(app: &AppState) -> Vec<(SettingItem, &'static str, String, Color)> {
    let l = app.lang();
    let mut rows: Vec<(SettingItem, &'static str, String, Color)> = Vec::new();

    let on_off = |b: bool| -> (String, Color) {
        if b {
            (l.t(Tr::On).to_string(), Color::LightGreen)
        } else {
            (l.t(Tr::Off).to_string(), Color::DarkGray)
        }
    };

    match app.active_tab {
        SettingsTab::Connection => {
            let mode_val = if app.is_network {
                l.t(Tr::Network).to_string()
            } else {
                l.t(Tr::Serial).to_string()
            };
            rows.push((
                SettingItem::TransportMode,
                l.t(Tr::Mode),
                mode_val,
                Color::LightCyan,
            ));

            if app.is_network {
                let proto_name = match app.net_cfg.protocol {
                    NetProtocol::TcpClient | NetProtocol::TcpServer => "TCP",
                    NetProtocol::UdpClient | NetProtocol::UdpServer => "UDP",
                    NetProtocol::Ssh => "SSH",
                    NetProtocol::Telnet => "Telnet",
                    NetProtocol::WebSocket => "WS/WSS",
                };
                let host_val = if app.editing_item == Some(SettingItem::NetHost) {
                    app.edit_buf.clone()
                } else {
                    app.net_cfg.host.clone()
                };
                let port_val = if app.editing_item == Some(SettingItem::NetPort) {
                    app.edit_buf.clone()
                } else {
                    app.net_cfg.port.to_string()
                };
                rows.push((
                    SettingItem::NetProtocol,
                    l.t(Tr::Protocol),
                    proto_name.to_string(),
                    Color::White,
                ));
                if matches!(
                    app.net_cfg.protocol,
                    NetProtocol::TcpClient
                        | NetProtocol::TcpServer
                        | NetProtocol::UdpClient
                        | NetProtocol::UdpServer
                ) {
                    let role_name = if matches!(
                        app.net_cfg.protocol,
                        NetProtocol::TcpServer | NetProtocol::UdpServer
                    ) {
                        l.t(Tr::Server)
                    } else {
                        l.t(Tr::Client)
                    };
                    rows.push((
                        SettingItem::NetRole,
                        l.t(Tr::Role),
                        role_name.to_string(),
                        Color::White,
                    ));
                }
                let host_label = if app.net_cfg.protocol == NetProtocol::WebSocket {
                    l.t(Tr::HostUrl)
                } else {
                    l.t(Tr::HostIp)
                };
                rows.push((SettingItem::NetHost, host_label, host_val, Color::LightYellow));
                rows.push((
                    SettingItem::NetPort,
                    l.t(Tr::PortNum),
                    port_val,
                    Color::LightYellow,
                ));

                match app.net_cfg.protocol {
                    NetProtocol::TcpClient | NetProtocol::Telnet | NetProtocol::WebSocket => {}
                    NetProtocol::Ssh => {
                        let user_val = if app.editing_item == Some(SettingItem::SshUser) {
                            app.edit_buf.clone()
                        } else if app.net_cfg.ssh_user.is_empty() {
                            "root".to_string()
                        } else {
                            app.net_cfg.ssh_user.clone()
                        };
                        let pass_val = if app.editing_item == Some(SettingItem::SshPassword) {
                            "*".repeat(app.edit_buf.chars().count())
                        } else if app.net_cfg.ssh_password.is_empty() {
                            l.t(Tr::None).to_string()
                        } else {
                            "*".repeat(app.net_cfg.ssh_password.chars().count().min(12))
                        };
                        let key_val = if app.editing_item == Some(SettingItem::SshKeyPath) {
                            app.edit_buf.clone()
                        } else if app.net_cfg.ssh_key_path.is_empty() {
                            l.t(Tr::None).to_string()
                        } else {
                            app.net_cfg.ssh_key_path.clone()
                        };
                        rows.push((
                            SettingItem::SshUser,
                            l.t(Tr::User),
                            user_val,
                            Color::LightYellow,
                        ));
                        rows.push((
                            SettingItem::SshPassword,
                            l.t(Tr::Password),
                            pass_val,
                            Color::LightYellow,
                        ));
                        rows.push((
                            SettingItem::SshKeyPath,
                            l.t(Tr::PrivateKey),
                            key_val,
                            Color::LightYellow,
                        ));
                    }
                    NetProtocol::TcpServer => {
                        let idle_val = if app.net_cfg.idle_timeout_secs == 0 {
                            l.t(Tr::Off).to_string()
                        } else {
                            format!("{}{}", app.net_cfg.idle_timeout_secs, l.t(Tr::SecUnit))
                        };
                        rows.push((
                            SettingItem::NetIdleTimeout,
                            l.t(Tr::IdleTimeout),
                            idle_val,
                            Color::White,
                        ));
                    }
                    NetProtocol::UdpClient => {
                        let lp_val = if app.editing_item == Some(SettingItem::NetLocalPort) {
                            app.edit_buf.clone()
                        } else if app.net_cfg.local_port == 0 {
                            l.t(Tr::AutoVal).to_string()
                        } else {
                            app.net_cfg.local_port.to_string()
                        };
                        rows.push((
                            SettingItem::NetLocalPort,
                            l.t(Tr::LocalPort),
                            lp_val,
                            Color::LightYellow,
                        ));
                        let (v, c) = on_off(app.net_cfg.udp_broadcast);
                        rows.push((
                            SettingItem::NetBroadcast,
                            l.t(Tr::Broadcast),
                            v,
                            c,
                        ));
                        let mc_val = if app.editing_item == Some(SettingItem::NetMulticast) {
                            app.edit_buf.clone()
                        } else if app.net_cfg.multicast_addr.is_empty() {
                            l.t(Tr::None).to_string()
                        } else {
                            app.net_cfg.multicast_addr.clone()
                        };
                        rows.push((
                            SettingItem::NetMulticast,
                            l.t(Tr::Multicast),
                            mc_val,
                            Color::LightYellow,
                        ));
                    }
                    NetProtocol::UdpServer => {
                        let mc_val = if app.editing_item == Some(SettingItem::NetMulticast) {
                            app.edit_buf.clone()
                        } else if app.net_cfg.multicast_addr.is_empty() {
                            l.t(Tr::None).to_string()
                        } else {
                            app.net_cfg.multicast_addr.clone()
                        };
                        rows.push((
                            SettingItem::NetMulticast,
                            l.t(Tr::Multicast),
                            mc_val,
                            Color::LightYellow,
                        ));
                    }
                }
            } else {
                let port_val = if app.serial_cfg.port_name.is_empty() {
                    l.t(Tr::NoPort).to_string()
                } else {
                    app.cached_ports
                        .iter()
                        .find(|p| p.port_name.eq_ignore_ascii_case(&app.serial_cfg.port_name))
                        .map(|p| p.display_name.clone())
                        .unwrap_or_else(|| app.serial_cfg.port_name.clone())
                };
                let baud_val = if app.editing_item == Some(SettingItem::BaudRate) {
                    app.edit_buf.clone()
                } else {
                    app.serial_cfg.baud_rate.to_string()
                };
                rows.push((
                    SettingItem::SerialPort,
                    l.t(Tr::SerialPort),
                    port_val,
                    Color::White,
                ));
                rows.push((
                    SettingItem::BaudRate,
                    l.t(Tr::BaudRate),
                    baud_val,
                    Color::White,
                ));
                rows.push((
                    SettingItem::DataBits,
                    l.t(Tr::DataBits),
                    app.serial_cfg.data_bits.label().to_string(),
                    Color::White,
                ));
                rows.push((
                    SettingItem::Parity,
                    l.t(Tr::Parity),
                    app.serial_cfg.parity.label().to_string(),
                    Color::White,
                ));
                rows.push((
                    SettingItem::StopBits,
                    l.t(Tr::StopBits),
                    app.serial_cfg.stop_bits.label().to_string(),
                    Color::White,
                ));
                rows.push((
                    SettingItem::FlowControl,
                    l.t(Tr::FlowCtrl),
                    app.serial_cfg.flow_control.label().to_string(),
                    Color::White,
                ));
            }
        }
        SettingsTab::Advanced => {
            rows.push((
                SettingItem::Charset,
                l.t(Tr::Encoding),
                app.serial_cfg.out_charset.label().to_string(),
                Color::White,
            ));
            rows.push((
                SettingItem::Newline,
                l.t(Tr::Newline),
                app.serial_cfg.newline.short_label().to_string(),
                Color::White,
            ));
            let (v, c) = on_off(app.timestamp);
            rows.push((SettingItem::Timestamp, l.t(Tr::Timestamp), v, c));
            let (v, c) = on_off(app.serial_cfg.echo_mode);
            rows.push((SettingItem::Echo, l.t(Tr::LocalEcho), v, c));
            let (v, c) = on_off(app.auto_reconnect);
            rows.push((
                SettingItem::AutoReconnect,
                l.t(Tr::AutoReconnect),
                v,
                c,
            ));
            let (v, c) = on_off(app.show_input_box);
            rows.push((
                SettingItem::ShowInputBox,
                l.t(Tr::InputBox),
                v,
                c,
            ));
            let (v, c) = on_off(app.log_file.is_some());
            rows.push((SettingItem::SaveToFile, l.t(Tr::SaveLog), v, c));
            let (repeat_val, repeat_col) = if app.editing_item == Some(SettingItem::RepeatSend) {
                (format!("{}ms", app.edit_buf), Color::Yellow)
            } else if app.repeat_send {
                (format!("{}ms", app.repeat_interval_ms), Color::LightGreen)
            } else {
                (l.t(Tr::Off).to_string(), Color::DarkGray)
            };
            rows.push((
                SettingItem::RepeatSend,
                l.t(Tr::RepeatSend),
                repeat_val,
                repeat_col,
            ));
            let unit = l.t(Tr::LinesUnit);
            let (sb_val, sb_col) = if app.editing_item == Some(SettingItem::ScrollbackLines) {
                (format!("{}{unit}", app.edit_buf), Color::Yellow)
            } else if app.scrollback_lines == 0 {
                (l.t(Tr::Unlimited).to_string(), Color::LightCyan)
            } else {
                (format!("{}{unit}", app.scrollback_lines), Color::White)
            };
            rows.push((
                SettingItem::ScrollbackLines,
                l.t(Tr::Scrollback),
                sb_val,
                sb_col,
            ));
            let (ft_val, ft_col) = if app.is_connected() {
                (l.t(Tr::Select).to_string(), active_palette().accent)
            } else {
                (l.t(Tr::Disconnected).to_string(), Color::DarkGray)
            };
            rows.push((
                SettingItem::FileTransfer,
                l.t(Tr::FileTransfer),
                ft_val,
                ft_col,
            ));
            if cfg!(windows) {
                let (wt_val, wt_col) = if app.wt_integrated {
                    (l.t(Tr::UninstallAction).to_string(), active_palette().danger_fg)
                } else {
                    (l.t(Tr::IntegrateAction).to_string(), active_palette().accent)
                };
                rows.push((
                    SettingItem::IntegrateWindowsTerminal,
                    "Windows Terminal",
                    wt_val,
                    wt_col,
                ));
            }
            let (vs_val, vs_col) = if app.vscode_integrated {
                (l.t(Tr::UninstallAction).to_string(), active_palette().danger_fg)
            } else {
                (l.t(Tr::IntegrateAction).to_string(), active_palette().accent)
            };
            rows.push((
                SettingItem::IntegrateVsCode,
                "VS Code",
                vs_val,
                vs_col,
            ));
            rows.push((
                SettingItem::Language,
                l.t(Tr::Language),
                app.language_mode.label(l).to_string(),
                Color::White,
            ));
            let (upd_val, upd_col) = match &app.update_status {
                crate::updater::UpdateStatus::Idle => {
                    (l.t(Tr::CheckNow).to_string(), active_palette().accent)
                }
                crate::updater::UpdateStatus::Checking => {
                    (l.t(Tr::CheckingUpdate).to_string(), Color::Yellow)
                }
                crate::updater::UpdateStatus::UpToDate(v) => {
                    (format!("{} ({v})", l.t(Tr::UpToDate)), Color::LightGreen)
                }
                crate::updater::UpdateStatus::Available { version, .. } => {
                    (format!("{} {version}", l.t(Tr::UpdateTo)), Color::LightGreen)
                }
                crate::updater::UpdateStatus::Downloading(v) => {
                    (format!("{} {v}...", l.t(Tr::Updating)), Color::Yellow)
                }
                crate::updater::UpdateStatus::Updated(v) => {
                    (format!("{} ({v})", l.t(Tr::UpdateDone)), Color::LightGreen)
                }
                crate::updater::UpdateStatus::Error(e) => {
                    (e.clone(), active_palette().danger_fg)
                }
            };
            rows.push((
                SettingItem::CheckUpdate,
                l.t(Tr::CheckUpdate),
                upd_val,
                upd_col,
            ));
        }
    }

    rows
}

fn render_settings_pane(
    pane_area: Rect,
    app: &AppState,
    hitmap: &mut HitMap,
    buf: &mut Buffer,
) {
    if pane_area.height < 1 || pane_area.width < 12 {
        hitmap.visible_rows = 1;
        return;
    }

    let (list_outer, connect_area) =
        if app.active_tab == SettingsTab::Connection && pane_area.height >= 2 {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(1), Constraint::Length(1)])
                .split(pane_area);
            (chunks[0], Some(chunks[1]))
        } else {
            (pane_area, None)
        };

    let visible = list_outer.height as usize;
    hitmap.visible_rows = visible.max(1);

    let rows = build_setting_rows(app);
    let label_col_w = rows
        .iter()
        .map(|(_, l, _, _)| display_width(l))
        .max()
        .unwrap_or(8)
        .max(8);
    let total = rows.len();
    let max_scroll = total.saturating_sub(visible);
    let scroll = app.settings_scroll.min(max_scroll);

    let list_area = list_outer;

    let mut lines: Vec<Line> = Vec::with_capacity(visible);
    let pal = active_palette();
    for (offset, (item, label, val, val_col)) in
        rows.into_iter().skip(scroll).take(visible).enumerate()
    {
        let is_editing = app.editing_item == Some(item);
        let is_focused = !app.focus_terminal && !app.focus_input_in_split && app.selected_item == item;
        let row_bg = if is_editing {
            pal.edit_bg
        } else if is_focused {
            pal.focus_bg
        } else {
            pal.box_bg
        };

        let row_rect = Rect::new(list_area.x, list_area.y + offset as u16, list_area.width, 1);
        hitmap.items.push((row_rect, item));

        let label_pad = label_col_w.saturating_sub(display_width(label));
        let prefix = if is_focused { "›" } else { " " };
        let left_part = format!("{prefix} {label}{}: ", " ".repeat(label_pad));
        let left_w = display_width(&left_part);

        let label_style = Style::default()
            .fg(if is_focused { pal.text_fg } else { pal.dim_fg })
            .bg(row_bg);
        let resolved_val_col = if val_col == Color::White {
            pal.text_fg
        } else {
            val_col
        };
        let val_style = Style::default()
            .fg(if is_editing { Color::Yellow } else { resolved_val_col })
            .bg(row_bg)
            .add_modifier(Modifier::BOLD);

        if item.is_toggle() || item == SettingItem::RepeatSend || item == SettingItem::ScrollbackLines {
            let max_val_w = (list_area.width as usize).saturating_sub(left_w);
            let disp_val = if is_editing {
                let cur_b = app.edit_cursor.min(app.edit_buf.len());
                let (sliced, cur_w) = slice_horizontal_viewport(&val, cur_b, max_val_w);
                let cx = (list_area.x + left_w as u16 + cur_w as u16)
                    .min(list_area.x + list_area.width.saturating_sub(1));
                hitmap.input_cursor_pos = Some((cx, row_rect.y));
                sliced
            } else {
                truncate_to_width(&val, max_val_w)
            };
            let disp_w = display_width(&disp_val);
            if item.is_toggle() {
                let sw_x = list_area.x + left_w as u16;
                hitmap
                    .switches
                    .push((Rect::new(sw_x, row_rect.y, disp_w as u16, 1), item));
            }
            let right_style = if is_editing {
                Style::default()
                    .fg(Color::Yellow)
                    .bg(row_bg)
                    .add_modifier(Modifier::BOLD)
            } else if val_col == Color::DarkGray && is_focused {
                Style::default().fg(Color::Gray).bg(row_bg)
            } else if val_col == Color::DarkGray {
                Style::default().fg(Color::DarkGray).bg(row_bg)
            } else {
                Style::default()
                    .fg(val_col)
                    .bg(row_bg)
                    .add_modifier(Modifier::BOLD)
            };
            let right_pad = (list_area.width as usize).saturating_sub(left_w + disp_w);
            lines.push(Line::from(vec![
                Span::styled(left_part, label_style),
                Span::styled(disp_val, right_style),
                Span::styled(" ".repeat(right_pad), Style::default().bg(row_bg)),
            ]));
        } else {
            let max_val_w = (list_area.width as usize).saturating_sub(left_w);
            let val = if is_editing {
                let cur_b = app.edit_cursor.min(app.edit_buf.len());
                let cur_chars = app.edit_buf[..cur_b].chars().count();
                let (sliced, cur_w) = if item == SettingItem::SshPassword {
                    let stars = "*".repeat(app.edit_buf.chars().count());
                    slice_horizontal_viewport(&stars, cur_chars, max_val_w)
                } else {
                    slice_horizontal_viewport(&val, cur_b, max_val_w)
                };
                let cx = (list_area.x + left_w as u16 + cur_w as u16)
                    .min(list_area.x + list_area.width.saturating_sub(1));
                hitmap.input_cursor_pos = Some((cx, row_rect.y));
                sliced
            } else if item == SettingItem::SerialPort
                && !app.serial_cfg.port_name.is_empty()
                && display_width(&val) > max_val_w
            {
                truncate_to_width(&app.serial_cfg.port_name, max_val_w)
            } else {
                truncate_to_width(&val, max_val_w)
            };
            let used_w = left_w + display_width(&val);
            let right_pad = (list_area.width as usize).saturating_sub(used_w);
            lines.push(Line::from(vec![
                Span::styled(left_part, label_style),
                Span::styled(val, val_style),
                Span::styled(" ".repeat(right_pad), Style::default().bg(row_bg)),
            ]));
        }
    }
    Paragraph::new(lines)
        .style(Style::default().bg(pal.box_bg))
        .render(list_area, buf);

    if let Some(conn_rect) = connect_area {
        let l = app.lang();
        let is_focused = !app.focus_terminal
            && !app.focus_input_in_split
            && app.selected_item == SettingItem::ConnectToggle;
        let is_pressed = app.is_button_pressed(PressedButton::ConnectToggle);
        let (conn_val, conn_col, btn_bg) = if app.is_current_mode_connected() {
            (
                l.t(Tr::Disconnect),
                if is_pressed {
                    pal.btn_pressed_fg
                } else {
                    pal.danger_fg
                },
                if is_pressed {
                    pal.btn_pressed_bg
                } else if is_focused {
                    pal.focus_bg
                } else {
                    pal.btn_bg
                },
            )
        } else if app.is_connecting() {
            (
                l.t(Tr::Cancel),
                if is_pressed {
                    pal.btn_pressed_fg
                } else {
                    pal.warn_fg
                },
                if is_pressed {
                    pal.btn_pressed_bg
                } else if is_focused {
                    pal.focus_bg
                } else {
                    pal.btn_bg
                },
            )
        } else {
            (
                l.t(Tr::Connect),
                if is_pressed {
                    pal.btn_pressed_fg
                } else {
                    pal.accent
                },
                if is_pressed {
                    pal.btn_pressed_bg
                } else if is_focused {
                    pal.focus_bg
                } else {
                    pal.btn_bg
                },
            )
        };
        let avail = conn_rect.width as usize;
        let vw = conn_val.width();
        let left_pad = avail.saturating_sub(vw) / 2;
        let right_pad = avail.saturating_sub(left_pad + vw);
        let btn_text = format!("{}{conn_val}{}", " ".repeat(left_pad), " ".repeat(right_pad));
        let mut btn_style = Style::default().fg(conn_col).bg(btn_bg);
        if !is_pressed {
            btn_style = btn_style.add_modifier(Modifier::BOLD);
        }
        Paragraph::new(Line::from(Span::styled(btn_text, btn_style))).render(conn_rect, buf);
        hitmap.items.push((conn_rect, SettingItem::ConnectToggle));
    }

    if let Some(dd) = &app.dropdown {
        render_dropdown(buf, pane_area, list_area, dd, app, hitmap, label_col_w);
    }
}

fn render_dropdown(
    buf: &mut Buffer,
    box_rect: Rect,
    list_area: Rect,
    dd: &DropdownState,
    app: &AppState,
    hitmap: &mut HitMap,
    label_col_w: usize,
) {
    let options = app.dropdown_options(dd.item);
    if options.is_empty() {
        return;
    }

    let anchor_y = hitmap
        .items
        .iter()
        .find(|(_, item)| *item == dd.item)
        .map(|(r, _)| r.y)
        .unwrap_or(list_area.y);

    let total = options.len();
    let max_opt_w = options
        .iter()
        .map(|s| display_width(s) as u16)
        .max()
        .unwrap_or(4);
    let space_below = (box_rect.y + box_rect.height).saturating_sub(anchor_y + 1);
    let space_above = anchor_y.saturating_sub(box_rect.y);
    let max_clamp = box_rect.height.min(9);
    let ideal_h = if max_clamp <= 3 {
        max_clamp
    } else {
        (total as u16 + 2).clamp(3, max_clamp)
    };
    let (pop_h, pop_y) = if space_below >= ideal_h || space_below >= space_above {
        let h = ideal_h.min(space_below.max(3)).min(box_rect.height).max(3.min(box_rect.height));
        let y = (anchor_y + 1).min(box_rect.y + box_rect.height.saturating_sub(h));
        (h, y)
    } else {
        let h = ideal_h.min(space_above.max(3)).min(box_rect.height).max(3.min(box_rect.height));
        let y = anchor_y.saturating_sub(h).max(box_rect.y);
        (h, y)
    };
    let need_sb = total > (pop_h.saturating_sub(2) as usize);
    let extra_w = if need_sb { 5 } else { 4 };
    let col_offset = (label_col_w as u16).saturating_add(3);
    let value_col_w = list_area.width.saturating_sub(col_offset);
    let pop_w = (max_opt_w + extra_w)
        .max(value_col_w)
        .min(box_rect.width.saturating_sub(2))
        .max(16.min(box_rect.width));

    let pop_x = (list_area.x + col_offset).min(box_rect.x + box_rect.width.saturating_sub(pop_w));

    let pop_rect = Rect::new(pop_x, pop_y, pop_w, pop_h);
    hitmap.dropdown_area = Some(pop_rect);

    let pal = active_palette();
    Clear.render(pop_rect, buf);
    let menu_bg = pal.menu_bg;
    let block = Block::default()
        .borders(Borders::TOP | Borders::BOTTOM)
        .border_style(Style::default().fg(pal.border))
        .style(Style::default().bg(menu_bg));
    let inner = block.inner(pop_rect);
    block.render(pop_rect, buf);

    let vis = inner.height as usize;
    hitmap.dropdown_visible_rows = vis.max(1);
    if vis == 0 || inner.width == 0 {
        return;
    }

    let max_scroll = total.saturating_sub(vis);
    let start = dd.scroll.min(max_scroll);

    let dd_list_area = inner;

    let mut lines: Vec<Line> = Vec::with_capacity(vis);
    for (offset, label) in options.iter().skip(start).take(vis).enumerate() {
        let idx = start + offset;
        let is_sel = idx == dd.selected;
        let style = if is_sel {
            Style::default()
                .fg(pal.text_fg)
                .bg(pal.focus_bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(pal.text_fg).bg(menu_bg)
        };
        let row_rect = Rect::new(
            dd_list_area.x,
            dd_list_area.y + offset as u16,
            dd_list_area.width,
            1,
        );
        hitmap.dropdown_rows.push((row_rect, idx));
        let pad = (dd_list_area.width as usize).saturating_sub(label.width() + 1);
        lines.push(Line::from(Span::styled(
            format!(" {label}{}", " ".repeat(pad)),
            style,
        )));
    }

    Paragraph::new(lines)
        .style(Style::default().bg(menu_bg))
        .render(dd_list_area, buf);
}

fn render_scrollbar(
    sb: Rect,
    buf: &mut Buffer,
    visible: usize,
    total: usize,
    start: usize,
    max_scroll: usize,
    style: Style,
) -> ScrollbarInfo {
    let total_h = sb.height as usize;
    let has_arrows = total_h >= 3;
    let track_h = if has_arrows { total_h - 2 } else { total_h };
    let thumb_len = ((visible * track_h) / total.max(1)).clamp(1, track_h);
    let track_span = track_h.saturating_sub(thumb_len);
    let thumb_start = if max_scroll == 0 || track_span == 0 {
        0
    } else {
        (start * track_span + max_scroll / 2) / max_scroll
    };
    let thumb_end = thumb_start + thumb_len;
    let bg = style.bg.unwrap_or(Color::Reset);
    let track_style = Style::default().fg(Color::DarkGray).bg(bg);
    let mut sb_lines: Vec<Line> = Vec::with_capacity(total_h);
    if has_arrows {
        let up_style = if start > 0 { style } else { track_style };
        sb_lines.push(Line::from(Span::styled("▲", up_style)));
    }
    for r in 0..track_h {
        if r >= thumb_start && r < thumb_end {
            sb_lines.push(Line::from(Span::styled("█", style)));
        } else {
            sb_lines.push(Line::from(Span::styled("░", track_style)));
        }
    }
    if has_arrows {
        let down_style = if start < max_scroll { style } else { track_style };
        sb_lines.push(Line::from(Span::styled("▼", down_style)));
    }
    Paragraph::new(sb_lines).render(sb, buf);
    ScrollbarInfo {
        rect: sb,
        max_scroll,
        thumb_len,
    }
}

pub(crate) fn char_display_width(ch: char) -> usize {
    unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0)
        + usize::from(matches!(ch, '\u{FF9E}' | '\u{FF9F}'))
}

pub(crate) fn display_width(text: &str) -> usize {
    text.chars().map(char_display_width).sum()
}

fn is_grapheme_extender(ch: char) -> bool {
    matches!(ch, '\u{FE0E}' | '\u{FE0F}' | '\u{200D}' | '\u{FF9E}' | '\u{FF9F}')
        || (unicode_width::UnicodeWidthChar::width(ch) == Some(0) && ch != '\n' && ch != '\r')
}

pub(crate) fn next_grapheme_boundary(s: &str, idx: usize) -> usize {
    let idx = idx.min(s.len());
    let mut iter = s[idx..].char_indices();
    let Some((_, first)) = iter.next() else {
        return idx;
    };
    let mut end = idx + first.len_utf8();
    let mut prev_zwj = first == '\u{200D}';
    for (rel, ch) in iter {
        if prev_zwj {
            end = idx + rel + ch.len_utf8();
            prev_zwj = ch == '\u{200D}';
            continue;
        }
        if is_grapheme_extender(ch) {
            end = idx + rel + ch.len_utf8();
            prev_zwj = ch == '\u{200D}';
            continue;
        }
        break;
    }
    end
}

pub(crate) fn prev_grapheme_boundary(s: &str, idx: usize) -> usize {
    let idx = idx.min(s.len());
    if idx == 0 {
        return 0;
    }
    let mut cur = 0usize;
    while cur < idx {
        let next = next_grapheme_boundary(s, cur);
        if next >= idx {
            return cur;
        }
        cur = next;
    }
    0
}

pub(crate) fn wrap_input_line_count(raw: &str, content_width: u16) -> usize {
    let max_w = content_width.saturating_sub(3).max(1) as usize;
    wrap_input_with_offsets(raw, max_w).len().max(1)
}

fn wrap_input_with_offsets(raw: &str, max_w: usize) -> Vec<(usize, usize, String)> {
    let mut wrapped: Vec<(usize, usize, String)> = Vec::new();
    let mut line_start = 0usize;
    for logical in raw.split('\n') {
        let mut cur = String::new();
        let mut cur_w = 0usize;
        let mut seg_start = line_start;
        let mut rel_idx = 0usize;
        while rel_idx < logical.len() {
            let next_rel = next_grapheme_boundary(logical, rel_idx);
            let cluster = &logical[rel_idx..next_rel];
            let cw = display_width(cluster);
            if cur_w + cw > max_w && !cur.is_empty() {
                let end_b = line_start + rel_idx;
                wrapped.push((seg_start, end_b, cur));
                cur = String::new();
                cur_w = 0;
                seg_start = end_b;
            }
            cur.push_str(cluster);
            cur_w += cw;
            rel_idx = next_rel;
        }
        let line_end = line_start + logical.len();
        wrapped.push((seg_start, line_end, cur));
        line_start = line_end + 1;
    }
    wrapped
}

fn render_input_pane(
    area: Rect,
    app: &AppState,
    hitmap: &mut HitMap,
    buf: &mut Buffer,
    is_focused: bool,
) {
    if area.width <= 1 || area.height == 0 {
        hitmap.input_max_scroll = 0;
        return;
    }
    let vis_h = area.height as usize;
    let raw = &app.pre_input_buf;

    let full_max_w = area.width.saturating_sub(3) as usize;
    let wrapped = wrap_input_with_offsets(raw, full_max_w.max(1));
    let text_area = area;

    let total = wrapped.len();
    let max_scroll = total.saturating_sub(vis_h);
    hitmap.input_max_scroll = max_scroll;
    let start = if app.input_follow_bottom {
        max_scroll
    } else {
        app.input_scroll.min(max_scroll)
    };

    hitmap.input_text_area = Some(text_area);
    let pal = active_palette();
    let max_w = text_area.width.saturating_sub(3) as usize;
    let cur_b = app.pre_input_cursor.min(raw.len());
    let sel = app.pre_input_selection();
    let norm_style = Style::default().fg(pal.term_fg).bg(pal.term_bg);
    let prompt_style = Style::default()
        .fg(pal.accent)
        .bg(pal.term_bg)
        .add_modifier(Modifier::BOLD);
    let sel_style = Style::default().fg(pal.sel_fg).bg(pal.sel_bg);
    let mut lines: Vec<Line> = Vec::with_capacity(vis_h);
    for (row_idx, (seg_start, seg_end, line_str)) in
        wrapped.into_iter().skip(start).take(vis_h).enumerate()
    {
        hitmap.input_line_ranges.push((seg_start, seg_end));
        let mut spans: Vec<Span> = Vec::new();
        if start == 0 && row_idx == 0 {
            spans.push(Span::styled(">", prompt_style));
            spans.push(Span::styled(" ", norm_style));
        } else {
            spans.push(Span::styled("  ", norm_style));
        }
        let mut used_w = 0usize;
        let mut cursor_recorded = false;
        let mut run = String::new();
        let mut run_selected = false;
        let mut rel_b = 0usize;
        while rel_b < line_str.len() {
            let next_rel = next_grapheme_boundary(&line_str, rel_b);
            let cluster = &line_str[rel_b..next_rel];
            let abs_b = seg_start + rel_b;
            if is_focused && !cursor_recorded && cur_b >= abs_b && cur_b < seg_start + next_rel {
                let cx = (text_area.x + 2 + used_w as u16)
                    .min(text_area.x + text_area.width.saturating_sub(1));
                hitmap.input_cursor_pos = Some((cx, text_area.y + row_idx as u16));
                cursor_recorded = true;
            }
            let in_sel = sel.is_some_and(|(s, e)| abs_b >= s && abs_b < e);
            if !run.is_empty() && in_sel != run_selected {
                spans.push(Span::styled(
                    std::mem::take(&mut run),
                    if run_selected { sel_style } else { norm_style },
                ));
            }
            run_selected = in_sel;
            run.push_str(cluster);
            used_w += display_width(cluster);
            rel_b = next_rel;
        }
        if !run.is_empty() {
            spans.push(Span::styled(
                run,
                if run_selected { sel_style } else { norm_style },
            ));
        }
        if is_focused && !cursor_recorded && cur_b >= seg_start && cur_b <= seg_end {
            let cx = (text_area.x + 2 + used_w as u16)
                .min(text_area.x + text_area.width.saturating_sub(1));
            hitmap.input_cursor_pos = Some((cx, text_area.y + row_idx as u16));
        }
        let pad = max_w.saturating_sub(used_w);
        spans.push(Span::styled(" ".repeat(pad + 1), norm_style));
        lines.push(Line::from(spans));
    }
    Paragraph::new(lines)
        .style(Style::default().bg(pal.term_bg))
        .render(text_area, buf);
}

type BarItem = (Option<PreInputAction>, String, Color, Color, bool);

#[derive(Clone, Copy)]
struct BarStyle {
    sep_ch: &'static str,
    border: Style,
    min_right_keep: usize,
}

fn render_border_bar(
    bar_rect: Rect,
    buf: &mut Buffer,
    hitmap: &mut HitMap,
    style: BarStyle,
    left_items: Vec<BarItem>,
    mut right_items: Vec<BarItem>,
) {
    let sep_ch = style.sep_ch;
    let border_style = style.border;
    let min_right_keep = style.min_right_keep;
    let left_w: u16 = left_items
        .iter()
        .map(|(_, l, _, _, _)| l.width() as u16)
        .sum::<u16>()
        + (left_items.len() as u16).saturating_sub(1);

    while right_items.len() > min_right_keep {
        let rw: u16 = right_items
            .iter()
            .map(|(_, l, _, _, _)| l.width() as u16)
            .sum::<u16>()
            + (right_items.len() as u16).saturating_sub(1);
        if bar_rect.width > 1 + left_w + 1 + rw {
            break;
        }
        right_items.remove(0);
    }

    let right_w: u16 = right_items
        .iter()
        .map(|(_, l, _, _, _)| l.width() as u16)
        .sum::<u16>()
        + (right_items.len() as u16).saturating_sub(1);
    let split_right = bar_rect.width > 1 + left_w + 1 + right_w;

    let mut spans: Vec<Span> = Vec::new();
    let mut bx = bar_rect.x;
    let max_bx = bar_rect.x + bar_rect.width;

    if bar_rect.width > 1 {
        spans.push(Span::styled(sep_ch, border_style));
        bx += 1;
    }

    let push_item = |spans: &mut Vec<Span<'static>>,
                     bx: &mut u16,
                     hitmap: &mut HitMap,
                     action: Option<PreInputAction>,
                     label: String,
                     fg: Color,
                     bg: Color,
                     bold: bool| {
        if *bx >= max_bx {
            return;
        }
        let avail = max_bx.saturating_sub(*bx);
        let w = (label.width() as u16).min(avail);
        if w == 0 {
            return;
        }
        let mut style = Style::default().fg(fg).bg(bg);
        if bold {
            style = style.add_modifier(Modifier::BOLD);
        }
        spans.push(Span::styled(label, style));
        if let Some(act) = action {
            hitmap
                .pre_input_buttons
                .push((Rect::new(*bx, bar_rect.y, w, 1), act));
        }
        *bx += w;
    };

    for (idx, (action, label, fg, bg, bold)) in left_items.into_iter().enumerate() {
        if idx > 0 && bx < max_bx {
            spans.push(Span::styled(sep_ch, border_style));
            bx += 1;
        }
        push_item(&mut spans, &mut bx, hitmap, action, label, fg, bg, bold);
    }

    if split_right {
        let right_target = max_bx.saturating_sub(right_w + 1);
        let gap = right_target.saturating_sub(bx);
        if gap > 0 {
            spans.push(Span::styled(sep_ch.repeat(gap as usize), border_style));
            bx += gap;
        }
    } else if bx < max_bx {
        spans.push(Span::styled(sep_ch, border_style));
        bx += 1;
    }

    for (idx, (action, label, fg, bg, bold)) in right_items.into_iter().enumerate() {
        if idx > 0 && bx < max_bx {
            spans.push(Span::styled(sep_ch, border_style));
            bx += 1;
        }
        push_item(&mut spans, &mut bx, hitmap, action, label, fg, bg, bold);
    }

    if bx < max_bx {
        spans.push(Span::styled(
            sep_ch.repeat((max_bx - bx) as usize),
            border_style,
        ));
    }

    Paragraph::new(Line::from(spans)).render(bar_rect, buf);
}

pub fn render_screen(screen_area: Rect, app: &AppState, hitmap: &mut HitMap) -> Buffer {
    hitmap.items.clear();
    hitmap.switches.clear();
    hitmap.dropdown_area = None;
    hitmap.dropdown_rows.clear();
    hitmap.dropdown_visible_rows = 0;
    hitmap.pre_input_buttons.clear();
    hitmap.pre_input_top_y = None;
    hitmap.settings_area = None;
    hitmap.input_area = None;
    hitmap.input_text_area = None;
    hitmap.input_cursor_pos = None;
    hitmap.input_line_ranges.clear();
    hitmap.term_sb = None;
    hitmap.settings_sb = None;
    hitmap.input_sb = None;
    hitmap.dropdown_sb = None;
    hitmap.input_max_scroll = 0;

    let mut full_buf = Buffer::empty(screen_area);
    let pal = active_palette();
    if screen_area.width == 0 || screen_area.height == 0 {
        hitmap.term_area = screen_area;
        hitmap.box_area = Rect::default();
        return full_buf;
    }

    let top_bar_h = app.top_bar_height(screen_area.height);
    let settings_h = app.top_settings_height(screen_area.height);
    let bottom_bar_h = app.bottom_bar_height(screen_area.height);
    let input_h = app.bottom_input_height(screen_area.width, screen_area.height);
    let term_h = screen_area
        .height
        .saturating_sub(top_bar_h + settings_h + input_h + bottom_bar_h);

    let term_rect = Rect::new(
        screen_area.x,
        screen_area.y + top_bar_h + settings_h,
        screen_area.width,
        term_h,
    );
    if term_rect.height > 0 && term_rect.width > 1 {
        let content_rect = Rect::new(
            term_rect.x,
            term_rect.y,
            term_rect.width - 1,
            term_rect.height,
        );
        let sb_rect = Rect::new(
            term_rect.x + term_rect.width - 1,
            term_rect.y,
            1,
            term_rect.height,
        );
        hitmap.term_area = content_rect;
        render_terminal_pane(content_rect, app, &mut full_buf);

        let visible = sb_rect.height as usize;
        let (total, start, max_scroll) =
            if app.search_open && app.search_filter && !app.pre_input_buf.is_empty() {
                let total = app.filter_lines.len();
                let max_scroll = total.saturating_sub(visible);
                let cur_sb = app.filter_scroll.min(max_scroll);
                (total, max_scroll.saturating_sub(cur_sb), max_scroll)
            } else {
                let max_scroll = app.term_max_sb;
                let cur_sb = app.term_parser.screen().scrollback().min(max_scroll);
                (
                    visible.saturating_add(max_scroll),
                    max_scroll.saturating_sub(cur_sb),
                    max_scroll,
                )
            };
        if max_scroll > 0 {
            let thumb_fg = if app.dragging_scrollbar == Some(ScrollbarTarget::Terminal) {
                Color::White
            } else {
                pal.dim_fg
            };
            hitmap.term_sb = Some(render_scrollbar(
                sb_rect,
                &mut full_buf,
                visible,
                total,
                start,
                max_scroll,
                Style::default().fg(thumb_fg).bg(pal.term_bg),
            ));
        } else {
            let track_style = Style::default().fg(pal.border).bg(pal.term_bg);
            let mut track: Vec<Line> = Vec::with_capacity(visible);
            if visible >= 3 {
                track.push(Line::from(Span::styled("▲", track_style)));
                for _ in 1..visible - 1 {
                    track.push(Line::from(Span::styled("░", track_style)));
                }
                track.push(Line::from(Span::styled("▼", track_style)));
            } else {
                for _ in 0..visible {
                    track.push(Line::from(Span::styled("░", track_style)));
                }
            }
            Paragraph::new(track).render(sb_rect, &mut full_buf);
        }
    } else {
        hitmap.term_area = term_rect;
        if term_rect.height > 0 && term_rect.width > 0 {
            render_terminal_pane(term_rect, app, &mut full_buf);
        }
    }

    // Top bar (端口, 设置, 连接状态, 收发统计, 重置, 清屏, 退出)
    if top_bar_h > 0 {
        let top_rect = Rect::new(screen_area.x, screen_area.y, screen_area.width, 1);
        Paragraph::new(Line::from(Span::styled(
            " ".repeat(top_rect.width as usize),
            Style::default().bg(pal.box_bg),
        )))
        .render(top_rect, &mut full_buf);

        let top_inner = if top_rect.width > 2 {
            Rect::new(top_rect.x + 1, top_rect.y, top_rect.width - 2, 1)
        } else {
            top_rect
        };
        let border_style = Style::default().fg(pal.border).bg(pal.box_bg);
        let l = app.lang();
        let conn_active = app.in_settings && app.active_tab == SettingsTab::Connection;
        let adv_active = app.in_settings && app.active_tab == SettingsTab::Advanced;
        let mut top_left: Vec<BarItem> = vec![
            (
                Some(PreInputAction::TabConnection),
                format!(" {} ", l.t(Tr::PortTab)),
                if conn_active { pal.accent } else { pal.text_fg },
                pal.btn_bg,
                conn_active,
            ),
            (
                Some(PreInputAction::TabAdvanced),
                format!(" {} ", l.t(Tr::SettingsTab)),
                if adv_active { pal.accent } else { pal.text_fg },
                pal.btn_bg,
                adv_active,
            ),
        ];

        let spin_ch = ['⣷', '⣯', '⣟', '⡿', '⢿', '⣻', '⣽', '⣾'][app.spinner_idx % 8];
        let xfer_active = app.zmodem.is_some() || app.xymodem.is_some();
        let (port_badge, port_col) = if let Some(conn_net) = app.connected_is_network() {
            let target = if conn_net {
                format!("{}:{}", app.net_cfg.host, app.net_cfg.port)
            } else if app.serial_cfg.port_name.is_empty() {
                String::new()
            } else {
                format!("{} {}", app.serial_cfg.port_name, app.serial_cfg.baud_rate)
            };
            let prefix = format!(" ● {}", l.t(Tr::Connected));
            let text = if target.is_empty() {
                format!("{prefix} ")
            } else {
                format!("{prefix} {target} ")
            };
            (text, Color::LightGreen)
        } else if app.is_connecting() {
            (
                format!(" {spin_ch} {} ", l.t(Tr::Connecting)),
                Color::Yellow,
            )
        } else {
            (
                format!(" ○ {} ", l.t(Tr::Disconnected)),
                Color::DarkGray,
            )
        };
        let rx_lbl = l.t(Tr::Rx);
        let tx_lbl = l.t(Tr::Tx);
        let stats_label = if app.show_transfer_rate {
            format!(
                " {rx_lbl}:{:<8} {tx_lbl}:{:<8} ",
                format!("{}/s", format_bytes_compact(app.rx_rate_bps)),
                format!("{}/s", format_bytes_compact(app.tx_rate_bps)),
            )
        } else {
            format!(
                " {rx_lbl}:{:<8} {tx_lbl}:{:<8} ",
                format_bytes_compact(app.rx_bytes),
                format_bytes_compact(app.tx_bytes)
            )
        };
        let top_right: Vec<BarItem> = vec![
            (None, port_badge, port_col, pal.box_bg, false),
            (
                Some(PreInputAction::ToggleStatsMode),
                stats_label,
                pal.accent,
                pal.box_bg,
                false,
            ),
            (
                Some(PreInputAction::ClearRx),
                format!(" {} ", l.t(Tr::ClearScreen)),
                pal.text_fg,
                pal.btn_bg,
                false,
            ),
            (
                Some(PreInputAction::Quit),
                format!(" {} ", l.t(Tr::Quit)),
                pal.danger_fg,
                pal.btn_bg,
                false,
            ),
        ];
        let apply_press = |items: Vec<BarItem>| -> Vec<BarItem> {
            items
                .into_iter()
                .map(|(act, label, fg, bg, bold)| {
                    if act.is_some_and(|a| app.is_button_pressed(PressedButton::PreInput(a))) {
                        (act, label, pal.btn_pressed_fg, pal.btn_pressed_bg, false)
                    } else {
                        (act, label, fg, bg, bold)
                    }
                })
                .collect()
        };
        if xfer_active {
            let (status_txt, prog_opt) = if let Some(zm) = &app.zmodem {
                (zm.status_text(), zm.progress_bytes())
            } else if let Some(xy) = &app.xymodem {
                (xy.status_text(), xy.progress_bytes())
            } else {
                (String::new(), None)
            };
            let cancel_label = format!(" {} ", l.t(Tr::Cancel));
            let cancel_w = display_width(&cancel_label) as u16;
            let pct_str = match prog_opt {
                Some((done, total)) if total > 0 => {
                    let pct = (done.saturating_mul(100) / total).min(100);
                    format!(" {pct:>3}%")
                }
                _ => String::new(),
            };
            let left_label = format!(" {spin_ch} {status_txt} ");
            let base_left_w: u16 = top_left
                .iter()
                .map(|(_, lbl, _, _, _)| display_width(lbl) as u16 + 1)
                .sum();
            let right_w: u16 = top_right
                .iter()
                .map(|(_, lbl, _, _, _)| display_width(lbl) as u16 + 1)
                .sum();
            let avail = top_inner.width.saturating_sub(base_left_w + right_w + 2);
            let left_w = display_width(&left_label) as u16;
            let pct_w = pct_str.len() as u16;
            let fixed_w = left_w + pct_w + cancel_w + 4;
            let bar_w = avail.saturating_sub(fixed_w).clamp(4, 24);
            let bar_str = if let Some((done, total)) = prog_opt {
                let filled = ((done.saturating_mul(bar_w as u64)) / total.max(1)).min(bar_w as u64) as usize;
                let empty = (bar_w as usize).saturating_sub(filled);
                format!("[{}{}]", "█".repeat(filled), "░".repeat(empty))
            } else {
                let pos = app.spinner_idx % (bar_w as usize).max(1);
                let mut s = String::with_capacity(bar_w as usize + 2);
                s.push('[');
                for i in 0..(bar_w as usize) {
                    if i == pos || (i + 1) % (bar_w as usize).max(1) == pos {
                        s.push('▓');
                    } else {
                        s.push('░');
                    }
                }
                s.push(']');
                s
            };
            top_left.push((None, left_label, pal.accent, pal.box_bg, false));
            top_left.push((
                None,
                format!("{bar_str}{pct_str}"),
                Color::LightGreen,
                pal.box_bg,
                false,
            ));
            top_left.push((
                Some(PreInputAction::CancelTransfer),
                cancel_label,
                pal.danger_fg,
                pal.btn_bg,
                false,
            ));
        }

        render_border_bar(
            top_inner,
            &mut full_buf,
            hitmap,
            BarStyle {
                sep_ch: " ",
                border: border_style,
                min_right_keep: 1,
            },
            apply_press(top_left),
            apply_press(top_right),
        );
    }

    // Bottom bordered resizable input box + bottom bar
    let bottom_y = screen_area.y + screen_area.height - bottom_bar_h - input_h;
    let bottom_total_h = input_h + bottom_bar_h;
    let box_rect = Rect::new(screen_area.x, bottom_y, screen_area.width, bottom_total_h);
    hitmap.box_area = box_rect;

    let build_search_items = |items: &mut Vec<BarItem>| {
        if app.search_open {
            let (count_str, count_col) = if app.search_regex && app.search_regex_err {
                ("ERR".to_string(), Color::LightRed)
            } else if app.search_matches.is_empty() {
                if app.pre_input_buf.is_empty() {
                    ("0/0".to_string(), Color::Gray)
                } else {
                    ("0".to_string(), Color::Gray)
                }
            } else {
                (
                    format!(
                        "{}/{}",
                        app.search_idx.map_or(0, |i| i + 1),
                        app.search_matches.len()
                    ),
                    Color::Gray,
                )
            };
            items.push((
                Some(PreInputAction::SearchPrev),
                " ↑ ".to_string(),
                pal.text_fg,
                pal.btn_bg,
                false,
            ));
            items.push((
                Some(PreInputAction::SearchNext),
                " ↓ ".to_string(),
                pal.text_fg,
                pal.btn_bg,
                false,
            ));
            items.push((None, format!(" {count_str} "), count_col, pal.term_bg, false));
            items.push((
                Some(PreInputAction::SearchRegex),
                " .* ".to_string(),
                if app.search_regex {
                    pal.accent
                } else {
                    pal.dim_fg
                },
                pal.btn_bg,
                app.search_regex,
            ));
            items.push((
                Some(PreInputAction::SearchCase),
                " Aa ".to_string(),
                if app.search_case_sensitive {
                    pal.accent
                } else {
                    pal.dim_fg
                },
                pal.btn_bg,
                app.search_case_sensitive,
            ));
            items.push((
                Some(PreInputAction::SearchFilter),
                format!(" {} ", app.lang().t(Tr::Filter)),
                if app.search_filter {
                    pal.accent
                } else {
                    pal.dim_fg
                },
                pal.btn_bg,
                app.search_filter,
            ));
        }
        items.push((
            Some(PreInputAction::Search),
            format!(" {} ", app.lang().t(Tr::Search)),
            if app.search_open {
                pal.accent
            } else {
                pal.text_fg
            },
            pal.btn_bg,
            app.search_open,
        ));
    };

    if input_h >= 2 {
        let input_box = Rect::new(screen_area.x, bottom_y, screen_area.width, input_h);
        hitmap.pre_input_top_y = Some(input_box.y);
        let border_style = Style::default().fg(pal.border).bg(pal.term_bg);
        let block = Block::default()
            .borders(Borders::TOP)
            .border_style(border_style)
            .style(Style::default().bg(pal.term_bg));
        let inner = block.inner(input_box);
        block.render(input_box, &mut full_buf);
        let content_inner = if inner.width > 2 {
            Rect::new(inner.x + 1, inner.y, inner.width - 2, inner.height)
        } else {
            inner
        };
        if content_inner.width > 1 && content_inner.height > 0 {
            hitmap.input_area = Some(content_inner);
            let input_focused = !app.focus_terminal && (!app.in_settings || app.focus_input_in_split);
            render_input_pane(content_inner, app, hitmap, &mut full_buf, input_focused);
        }
    }

    if bottom_bar_h > 0 && screen_area.width > 2 {
        let bar_y = screen_area.y + screen_area.height - 1;
        let bar_full = Rect::new(screen_area.x, bar_y, screen_area.width, 1);
        let border_style = Style::default().fg(pal.border).bg(pal.term_bg);
        if input_h >= 2 {
            Paragraph::new(Line::from(Span::styled(
                "─".repeat(screen_area.width as usize),
                border_style,
            )))
            .render(bar_full, &mut full_buf);
        } else {
            Paragraph::new(Line::from(Span::styled(
                " ".repeat(bar_full.width as usize),
                Style::default().bg(pal.term_bg),
            )))
            .render(bar_full, &mut full_buf);
        }

        let menu_bar = Rect::new(
            screen_area.x + 1,
            bar_y,
            screen_area.width.saturating_sub(2),
            1,
        );
        let sep_ch = if input_h >= 2 { "─" } else { " " };
        let left_items: Vec<BarItem> = Vec::new();
        let mut right_items: Vec<BarItem> = Vec::new();
        if app.show_input_box {
            let l = app.lang();
            build_search_items(&mut right_items);
            right_items.push((
                Some(PreInputAction::ClearSend),
                format!(" {} ", l.t(Tr::Clear)),
                pal.text_fg,
                pal.btn_bg,
                false,
            ));
            right_items.push((
                Some(PreInputAction::Send),
                format!(" {} ", l.t(Tr::Send)),
                pal.accent,
                pal.btn_bg,
                true,
            ));
        }

        let right_items = right_items
            .into_iter()
            .map(|(act, label, fg, bg, bold)| {
                if act.is_some_and(|a| app.is_button_pressed(PressedButton::PreInput(a))) {
                    (act, label, pal.btn_pressed_fg, pal.btn_pressed_bg, false)
                } else {
                    (act, label, fg, bg, bold)
                }
            })
            .collect();

        render_border_bar(
            menu_bar,
            &mut full_buf,
            hitmap,
            BarStyle {
                sep_ch,
                border: border_style,
                min_right_keep: 1,
            },
            left_items,
            right_items,
        );
    }

    // Top settings drawer (rendered last so dropdown overlays terminal cleanly)
    if settings_h >= 2 {
        let settings_box = Rect::new(
            screen_area.x,
            screen_area.y + top_bar_h,
            screen_area.width,
            settings_h,
        );
        let block = Block::default()
            .borders(Borders::TOP | Borders::BOTTOM)
            .border_style(Style::default().fg(pal.border))
            .style(Style::default().bg(pal.box_bg));
        let inner = block.inner(settings_box);
        block.render(settings_box, &mut full_buf);
        let content_inner = if inner.width > 2 {
            Rect::new(inner.x + 1, inner.y, inner.width - 2, inner.height)
        } else {
            inner
        };
        if content_inner.width > 1 && content_inner.height > 0 {
            hitmap.settings_area = Some(content_inner);
            render_settings_pane(content_inner, app, hitmap, &mut full_buf);
        }
    }

    full_buf
}
