<div align="center">

# Serial Terminal (`serial-terminal`)

**Cross-Platform Serial & Network Terminal Assistant**  
**在终端里使用的跨平台串口与网络调试工具（支持 Windows Terminal / VS Code 标签页集成）**

[![Version](https://img.shields.io/github/v/release/lovelyterry/SerialTerminal?style=flat-square&label=Version&color=2563eb)](https://github.com/lovelyterry/SerialTerminal/releases)
[![Windows](https://img.shields.io/badge/Platform-Windows-0078D6?style=flat-square&logo=data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0iI2ZmZmZmZiI%2BPHBhdGggZD0iTTMgM2g4LjV2OC41SDNWM3ptOS41IDBIMjF2OC41aC04LjVWM3pNMyAxMi41aDguNVYyMUgzdi04LjV6bTkuNSAwSDIxVjIxaC04LjV2LTguNXoiLz48L3N2Zz4%3D)](#)
[![macOS](https://img.shields.io/badge/Platform-macOS-000000?style=flat-square&logo=apple&logoColor=white)](#)
[![Linux](https://img.shields.io/badge/Platform-Linux-FCC624?style=flat-square&logo=linux&logoColor=black)](#)
[![Rust](https://img.shields.io/badge/Language-Rust-DEA584?style=flat-square&logo=rust&logoColor=black)](#)
[![Build](https://img.shields.io/github/actions/workflow/status/lovelyterry/SerialTerminal/release.yml?branch=main&style=flat-square&logo=githubactions&logoColor=white&label=Build)](https://github.com/lovelyterry/SerialTerminal/actions)
<br>
[![Protocols](https://img.shields.io/badge/Protocols-Serial%20%7C%20SSH%20%7C%20Telnet%20%7C%20WS%20%7C%20TCP%20%7C%20UDP-0078D4?style=flat-square)](#)

<p>
  <a href="#功能特性"><img src="https://img.shields.io/badge/语言-简体中文-1f6feb?style=flat-square" alt="简体中文"></a>
  <a href="#english"><img src="https://img.shields.io/badge/Language-English-24292f?style=flat-square" alt="English"></a>
</p>

[功能特性](#功能特性) · [安装与集成](#一安装与集成) · [从源码构建](#二从源码构建) · [使用说明](#三使用说明) · [鼠标与快捷键](#四鼠标与快捷键)

</div>

---

<a id="功能特性"></a>
<h2 align="center">✨ 功能特性</h2>

<p align="center">
<b>Serial Terminal</b> 是一款轻量级、跨平台的<b>串口与网络调试工具</b>，可直接运行在 <b>Windows Terminal</b>、<b>VS Code</b> 或任意 <b>Linux / macOS</b> 终端中，<br>
将<b>串口调试 (COM/UART)</b>、<b>SSH / Telnet / TCP / UDP / WebSocket</b> 以及 <b>X/Y/ZMODEM 文件传输</b>集成于单一可执行程序中。
</p>

- **串口调试 (Serial / UART / COM)**：自动检测串口设备，支持波特率、数据位、校验位、停止位、流控以及断线自动重连。
- **网络调试 (SSH / Telnet / TCP / UDP / WebSocket)**：支持 SSH（密码或私钥）、Telnet、WS/WSS、TCP（客户端/服务器）、UDP（客户端/服务器/组播）。
- **文件传输 (X/Y/ZMODEM)**：支持 ZMODEM、YMODEM、XMODEM，调用系统文件框选文件或保存；支持对端发起 ZMODEM 自动弹窗接收。
- **数据与编码**：支持 UTF-8 / GBK 等多编码切换。
- **搜索与过滤**：支持关键字高亮、正则、区分大小写，以及过滤模式（只显示命中行）。
- **常用辅助**：自动识别中/英文界面（可手动切换）、显示时间、保存到文件、循环发送、历史行数设置、收发计数与速率切换。

---

<a id="一安装与集成"></a>
<h2 align="center">📦 一、安装与集成</h2>

### 1. 放置程序
从 Releases 下载（或自行编译）`serial-terminal.exe`，放到固定目录，例如：

```text
C:\serial-terminal.exe
```

如需在任意终端直接输入 `serial-terminal` 启动，可将程序所在目录添加到系统环境变量 `Path` 中。

---

### 2. 集成到 Windows Terminal

1. 打开 **Windows Terminal**，按 `Ctrl + ,` 打开设置。
2. 点击左下角 **打开 JSON 文件**。
3. 在 `"profiles"` → `"list"` 中添加一项（注意修改为你的实际路径）：

```json
{
  "name": "串口与网络助手",
  "commandline": "C:\\serial-terminal.exe",
  "startingDirectory": "%USERPROFILE%\\Desktop"
}
```

4. 保存后，在新建标签页下拉菜单中即可选择 **串口与网络助手**。

> [!TIP]
> 字体建议选择 `Cascadia Mono` 或 `Consolas`，边框和字符对齐效果较好。

---

### 3. 集成到 VS Code

1. 打开 **VS Code**，按 `Ctrl + ,` 打开设置，点击右上角 **打开设置 (JSON)**。
2. 添加以下配置（注意修改为你的实际路径）：

```json
"terminal.integrated.profiles.windows": {
  "串口与网络助手": {
    "path": "C:\\serial-terminal.exe"
  }
}
```

3. 保存后，在底部终端面板右上角 `+` 号旁的下拉菜单中选择 **串口与网络助手** 即可。

---

<a id="二从源码构建"></a>
<h2 align="center">🛠️ 二、从源码构建</h2>

需要安装 Rust 工具链：

```bash
git clone https://github.com/lovelyterry/SerialTerminal.git
cd SerialTerminal
cargo build --release
```

编译产物位于 `target/release/serial-terminal`（Windows 下为 `target\release\serial-terminal.exe`）。

---

<a id="三使用说明"></a>
<h2 align="center">📖 三、使用说明</h2>

### 1. 连接串口
1. 点击 **`端口`**，**连接方式** 选 **串口**。
2. 选择 **串口号** 与 **波特率**（需要自定义波特率时，选中波特率行按 `e` 直接输入）。
3. 点击底部的 **`连接`** 开始通信；需要改参数或关闭时先点 **`断开`**。

### 2. 连接网络
1. 点击 **`端口`**，**连接方式** 选 **网络**。
2. 选择 **协议类型**：
   - **SSH**：填写主机、端口、用户名，可用密码或点击 **选择私钥** 选定本地私钥文件。
   - **Telnet / WS/WSS**：填写主机和端口后点击 **`连接`**。
   - **TCP / UDP**：在下方 **网络角色** 中选择 **客户端** 或 **服务器**。
3. 点击 **`连接`**。

### 3. 搜索与过滤
1. 点击右下角 **`搜索`**，底部输入框内容会实时作为搜索词。
2. 左侧展开控制项：**`↑` / `↓`**（上下一条）、**`.*`**（正则）、**`Aa`**（区分大小写）、**`过滤`**（只显示匹配行）。
3. 再次点击 **`搜索`** 或按 `Esc` 关闭。

### 4. 文件传输
1. 连接后打开 **`设置`** → **`文件传输`**。
2. 选择 ZMODEM / YMODEM / XMODEM 对应的发送或接收，在弹出的文件框中选好文件后自动开始传输，顶部状态栏显示进度。
3. 传输中按 `Esc` 可取消。

### 5. 常用设置（「设置」面板）

<div align="center">

| 选项 | 说明 |
| --- | --- |
| **字符编码** | 切换 UTF-8、GBK 等编码 |
| **发送新行** | 切换发送时附加的换行符 |
| **显示时间** | 在收到的数据前加上时间 |
| **本地回显** | 在屏幕上显示本地敲入的字符 |
| **自动重连** | 串口重插或网络意外断开后自动重连 |
| **显示输入框** | 关闭后隐藏底部输入区，扩大终端显示面积 |
| **保存到文件** | 选择文件持续记录收发内容，再点一次停止 |
| **循环发送** | 按设定毫秒间隔自动重复发送输入框内容（`0` 或留空关闭） |
| **历史行数** | 设置终端可回看的历史行数（`0` 或留空为无限） |
| **文件传输** | 选择 ZMODEM / YMODEM / XMODEM 发送或接收 |
| **界面语言** | 支持自动识别系统语言，或手动切换中文 / English |

</div>

---

<a id="四鼠标与快捷键"></a>
<h2 align="center">⌨️ 四、鼠标与快捷键</h2>

<div align="center">

| 操作 | 作用 |
| --- | --- |
| **点击 `收: ... 发: ...`** | 切换累计字节数 / 实时速率 |
| **点击中间终端区** | 自动收起顶部面板并切入直接输入 |
| **左键拖选 / 双击 / 三击** | 松开自动复制 / 选词 / 选行 |
| **鼠标右键** | 粘贴（若终端区有选中内容则先复制） |
| **拖动输入框上边框** | 调整输入框高度 |
| **`Enter` / `Ctrl + Enter`** | 输入框内换行 / 发送当前内容 |
| **`↑` / `↓`** | 翻阅历史发送记录 |
| **`Alt + S` / `F3` / `Esc`** | 开启搜索 / 下一条匹配 / 退出搜索、隐藏输入框或收起设置面板 |

</div>

---

<a id="english"></a>
<h2 align="center">🌐 English Documentation</h2>

<p align="center">
<b>Serial Terminal</b> is a lightweight, cross-platform <b>Serial Port &amp; Network Debugging Tool</b> that runs directly inside <b>Windows Terminal</b>, <b>VS Code</b>, or any <b>Linux / macOS</b> terminal—<br>
combining <b>Serial (COM/UART)</b>, <b>SSH / Telnet / TCP / UDP / WebSocket</b>, and <b>X/Y/ZMODEM file transfer</b> in a single executable.
</p>

### Features

- **Serial Port (Serial / UART / COM)**: Auto-detects serial devices; supports custom baud rates, data bits, parity, stop bits, flow control, and auto-reconnect.
- **Network (SSH / Telnet / TCP / UDP / WebSocket)**: Supports SSH (password or private key), Telnet, WS/WSS, TCP (Client / Server), and UDP (Client / Server / Multicast).
- **File Transfer (X/Y/ZMODEM)**: Supports ZMODEM, YMODEM, and XMODEM via native file dialogs, including automatic pop-up receive when triggered by the remote peer.
- **Data & Encoding**: Supports UTF-8 / GBK encoding switching.
- **Search & Filter**: Supports keyword highlighting, regular expressions, case sensitivity, and filter mode (show matching lines only).
- **Utilities**: Automatic Chinese/English UI detection (with manual switch), timestamps, log saving, timed repeat sending, scrollback configuration, and byte count / transfer rate toggle.

### Installation & Integration

1. Download `serial-terminal` from Releases (or build from source) and place it in a fixed folder (e.g. `C:\serial-terminal.exe`), optionally adding it to `PATH`.
2. **Windows Terminal**: Open Settings JSON (`Ctrl + ,`) and add a profile under `"profiles"` → `"list"`:

```json
{
  "name": "Serial Terminal",
  "commandline": "C:\\serial-terminal.exe",
  "startingDirectory": "%USERPROFILE%\\Desktop"
}
```

3. **VS Code**: Add to `"terminal.integrated.profiles.windows"` in Settings JSON:

```json
"terminal.integrated.profiles.windows": {
  "Serial Terminal": {
    "path": "C:\\serial-terminal.exe"
  }
}
```

### Build from Source

Requires the Rust toolchain:

```bash
git clone https://github.com/lovelyterry/SerialTerminal.git
cd SerialTerminal
cargo build --release
```

### Usage Overview

- **Serial**: Click **Port** → choose **Serial** → select port and baud rate (press `e` on the baud rate row to enter a custom value) → click **Connect**.
- **Network**: Click **Port** → choose **Network** → select **SSH / Telnet / WS/WSS / TCP / UDP** → fill in host/port (and role or key file if needed) → click **Connect**.
- **File Transfer**: Open **Settings** → **File Transfer** → pick ZMODEM / YMODEM / XMODEM send or receive (press `Esc` to cancel).
- **Search**: Click **Search** at the bottom right (or press `Alt + S`), toggle `.*` (regex), `Aa` (case-sensitive), or **Filter** mode; press `Esc` to close.

### Mouse & Shortcuts

<div align="center">

| Action | Description |
| --- | --- |
| **Click `Rx: ... Tx: ...`** | Toggle total bytes / live transfer rate |
| **Click terminal area** | Collapse top panel and switch to direct input |
| **Left drag / double / triple click** | Auto-copy selection / select word / select line |
| **Right click** | Paste (copies first if terminal text is selected) |
| **Drag input top border** | Resize input box height |
| **`Enter` / `Ctrl + Enter`** | New line / Send input |
| **`↑` / `↓`** | Browse send history |
| **`Alt + S` / `F3` / `Esc`** | Open search / Next match / Close search, hide input box, or collapse panel |

</div>

---

<div align="center">
  <sub>Made with ❤️ in Rust · <a href="https://github.com/lovelyterry/SerialTerminal/releases">Releases</a> · <a href="https://github.com/lovelyterry/SerialTerminal/actions">Actions</a></sub>
</div>
