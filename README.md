<div align="center">

<h1>Serial Terminal</h1>

<p>
  <strong>Cross-Platform Serial &amp; Network Terminal Assistant</strong><br>
  <sub>直接在终端里使用的串口与网络调试工具，支持添加到 Windows Terminal 和 VS Code 标签页</sub>
</p>

<p>
  <a href="https://github.com/lovelyterry/SerialTerminal/releases"><img src="https://img.shields.io/github/v/release/lovelyterry/SerialTerminal?style=flat-square&label=Version&color=2563eb" alt="Version"></a>
  <img src="https://img.shields.io/badge/Platform-Windows-0078D6?style=flat-square&logo=data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0iI2ZmZmZmZiI%2BPHBhdGggZD0iTTMgM2g4LjV2OC41SDNWM3ptOS41IDBIMjF2OC41aC04LjVWM3pNMyAxMi41aDguNVYyMUgzdi04LjV6bTkuNSAwSDIxVjIxaC04LjV2LTguNXoiLz48L3N2Zz4%3D" alt="Windows">
  <img src="https://img.shields.io/badge/Platform-macOS-000000?style=flat-square&logo=apple&logoColor=white" alt="macOS">
  <img src="https://img.shields.io/badge/Platform-Linux-FCC624?style=flat-square&logo=linux&logoColor=black" alt="Linux">
  <img src="https://img.shields.io/badge/Language-Rust-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust">
  <a href="https://github.com/lovelyterry/SerialTerminal/actions"><img src="https://img.shields.io/github/actions/workflow/status/lovelyterry/SerialTerminal/release.yml?branch=main&style=flat-square&logo=githubactions&logoColor=white&label=Build" alt="Build"></a>
  <br>
  <img src="https://img.shields.io/badge/Protocols-Serial%20%7C%20SSH%20%7C%20Telnet%20%7C%20WS%20%7C%20TCP%20%7C%20UDP-0078D4?style=flat-square" alt="Protocols">
</p>

<p>
  <a href="https://github.com/lovelyterry/SerialTerminal/releases"><img src="https://img.shields.io/badge/⬇️_Download_Latest-Releases-2ea44f?style=for-the-badge" alt="Download"></a>
</p>

<p>
  <a href="#preview">界面预览 Preview</a> &nbsp;·&nbsp;
  <a href="#features">功能介绍 Features</a> &nbsp;·&nbsp;
  <a href="#usage">使用说明 Usage</a> &nbsp;·&nbsp;
  <a href="#settings">常用设置 Settings</a> &nbsp;·&nbsp;
  <a href="#shortcuts">快捷键 Shortcuts</a>
</p>

</div>

---

<a id="preview"></a>
<h2 align="center">📸 界面预览 · Preview</h2>

<table align="center">
  <tr>
    <td width="50%" align="center">
      <img src="docs/images/port-panel.png" alt="端口配置界面 / Port Settings" width="100%">
      <br>
      <sub><b>端口配置 · Port &amp; Connection</b></sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/images/settings-panel.png" alt="设置面板 / General Settings" width="100%">
      <br>
      <sub><b>设置面板 · Settings &amp; Integration</b></sub>
    </td>
  </tr>
</table>

---

<a id="features"></a>
<h2 align="center">✨ 功能介绍 · Features</h2>

<p align="center">
  单文件免安装，支持在 <b>Windows Terminal</b>、<b>VS Code</b> 及 <b>Linux / macOS</b> 终端中直接运行。<br>
  <sub>A single standalone binary that runs directly in Windows Terminal, VS Code, or any Linux / macOS terminal.</sub>
</p>

<table align="center">
  <tr>
    <td width="50%" valign="top">
      <h4>🔌 串口调试 · Serial Debug</h4>
      自动识别可用串口，支持自定义波特率、数据位、校验位、停止位、流控和断线自动重连。<br>
      <sub>Auto-detects serial ports with custom baud rates, framing, flow control, and auto-reconnect.</sub>
    </td>
    <td width="50%" valign="top">
      <h4>🌐 网络调试 · Network Protocols</h4>
      支持 <b>SSH</b>、<b>Telnet</b>、<b>WS/WSS</b>、<b>TCP</b> 和 <b>UDP</b>。<br>
      <sub>Supports SSH, Telnet, WS/WSS, TCP, and UDP.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h4>📁 文件传输 · X / Y / ZMODEM</h4>
      通过系统文件框选文件收发；对端发起 ZMODEM 时自动弹窗接收，顶部显示进度条与取消按钮。<br>
      <sub>Native file dialogs for X/Y/ZMODEM, auto-receive popup for ZMODEM, and a top progress bar with cancel button.</sub>
    </td>
    <td width="50%" valign="top">
      <h4>🔍 搜索与过滤 · Search &amp; Filter</h4>
      支持关键字高亮、正则 <code>.*</code>、区分大小写 <code>Aa</code>，以及只看命中行的<b>过滤模式</b>。<br>
      <sub>Keyword highlighting, regex <code>.*</code>, case sensitivity <code>Aa</code>, and Filter mode for matching lines only.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h4>🧩 终端标签页集成 · Terminal Integration</h4>
      在「设置」里可直接把程序添加到 <b>Windows Terminal</b> 或 <b>VS Code</b>，不用手动改 JSON 配置。<br>
      <sub>Add or remove Serial Terminal in Windows Terminal and VS Code directly from Settings—no JSON editing needed.</sub>
    </td>
    <td width="50%" valign="top">
      <h4>🎨 编码与辅助 · Encoding &amp; Utilities</h4>
      支持 <b>UTF-8 / GBK</b> 切换、时间戳、保存日志、定时循环发送、多语言界面和收发速率统计。<br>
      <sub>UTF-8 / GBK encoding, timestamps, log saving, timed repeat send, multi-language UI, and live transfer stats.</sub>
    </td>
  </tr>
</table>

---

<a id="usage"></a>
<h2 align="center">📖 使用说明 · Usage</h2>

<table align="center">
  <tr>
    <td width="50%" valign="top">
      <h4>🔌 连接串口 · Serial</h4>
      <ol>
        <li>点击 <b>端口</b>，连接方式选择 <b>串口</b>。</li>
        <li>选择 <b>串口号</b> 与 <b>波特率</b>，选中波特率按 <kbd>e</kbd> 可自定义。</li>
        <li>点击底部 <b>连接</b> 开始通信。<br><sub>Click <b>Port</b> → <b>Serial</b> → pick port &amp; baud rate → <b>Connect</b>.</sub></li>
      </ol>
    </td>
    <td width="50%" valign="top">
      <h4>🌐 连接网络 · Network</h4>
      <ol>
        <li>点击 <b>端口</b>，连接方式选择 <b>网络</b>。</li>
        <li>选择 <b>SSH / Telnet / WS/WSS / TCP / UDP</b>，填写主机、端口与角色/私钥。</li>
        <li>点击底部 <b>连接</b>。<br><sub>Click <b>Port</b> → <b>Network</b> → choose protocol, host/port, role or key → <b>Connect</b>.</sub></li>
      </ol>
    </td>
  </tr>
</table>

---

<a id="settings"></a>
<h2 align="center">⚙️ 常用设置 · Settings</h2>

<div align="center">

| 选项 · Setting | 说明 · Description |
| :--- | :--- |
| **字符编码 · Charset** | 切换 `UTF-8`、`GBK` 等编码 · Switch encoding |
| **发送新行 · Newline** | 切换发送附加换行符 · Line ending appended on send |
| **显示时间 · Timestamp** | 在收到的数据前加上时间戳 · Prepend timestamps to received data |
| **本地回显 · Local Echo** | 在屏幕上显示本地敲入的字符 · Echo typed characters locally |
| **自动重连 · Auto Reconnect** | 串口重插或网络断开后自动重连 · Reconnect automatically on drop |
| **显示输入框 · Input Box** | 隐藏/显示底部输入区 · Show or hide the bottom input area |
| **保存到文件 · Save Log** | 选择文件持续记录收发内容 · Log session traffic to a file |
| **循环发送 · Repeat Send** | 按毫秒间隔重复发送 · Timed repeat send in ms |
| **历史行数 · Scrollback** | 设置终端可回看历史行数 · Max scrollback lines |
| **文件传输 · File Transfer** | 选择 ZMODEM / YMODEM / XMODEM 收发 · Send/receive via X/Y/ZMODEM |
| **终端集成 · Integration** | 添加到 Windows Terminal / VS Code 或移除 · Add/remove terminal profiles |
| **界面语言 · Language** | 自动识别系统语言或手动切换 · Auto-detect or manually switch UI language |

</div>

---

<a id="shortcuts"></a>
<h2 align="center">⌨️ 鼠标与快捷键 · Mouse &amp; Shortcuts</h2>

<div align="center">

| 操作 / 按键 · Action | 说明 · Description |
| :--- | :--- |
| **点击 `收: ... 发: ...` / `Rx / Tx`** | 切换累计字节数 / 实时速率 · Toggle total bytes / live rate |
| **点击中间终端区 · Click Terminal** | 自动收起顶部面板并切入直接输入 · Collapse panel &amp; focus terminal |
| **左键拖选 / 双击 / 三击** | 松开自动复制 / 选词 / 选行 · Auto-copy / select word / select line |
| **鼠标右键 · Right Click** | 粘贴 · Paste |
| **拖动输入框上边框 · Drag Border** | 调整输入框高度 · Resize bottom input box height |

</div>
