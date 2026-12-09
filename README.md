<div align="center">

<h1>Serial Terminal</h1>

<h3>Cross-Platform Serial &amp; Network Terminal Assistant</h3>
<p><strong>直接在终端里使用的串口与网络调试工具，支持添加到 Windows Terminal 和 VS Code 标签页</strong></p>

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
  <a href="#shortcuts">鼠标操作 Mouse</a>
</p>

</div>

---

<a id="preview"></a>
<h2 align="center">📸 界面预览 · Preview</h2>

<div align="center">
  <p>
    <img src="docs/images/port-panel.png" alt="端口配置界面 / Port Settings" width="100%"><br>
    <b>端口配置 · Port &amp; Connection</b>
  </p>
  <p>
    <img src="docs/images/settings-panel.png" alt="设置面板 / General Settings" width="100%"><br>
    <b>设置面板 · Settings &amp; Integration</b>
  </p>
</div>

---

<a id="features"></a>
<h2 align="center">✨ 功能介绍 · Features</h2>

<div align="center">

<p>单文件免安装，支持在 <b>Windows Terminal</b>、<b>VS Code</b> 及 <b>Linux / macOS</b> 终端中运行。</p>

<p><b>🔌 串口调试 · Serial</b> — 自动识别串口，支持自定义波特率、流控与断线重连</p>
<p><b>🌐 网络调试 · Network</b> — 支持 SSH / Telnet / WS / TCP / UDP</p>
<p><b>📁 文件传输 · X / Y / ZMODEM</b> — 系统文件框选文件收发，顶部实时进度条</p>
<p><b>🔍 搜索与过滤 · Search</b> — 支持高亮、正则 <code>.*</code>、大小写 <code>Aa</code> 与过滤模式</p>
<p><b>🧩 终端集成 · Integration</b> — 「设置」内一键添加或移除 Windows Terminal / VS Code</p>
<p><b>🎨 编码与辅助 · Utilities</b> — 支持 UTF-8 / GBK、时间戳、日志保存与循环发送</p>

</div>

---

<a id="usage"></a>
<h2 align="center">📖 使用说明 · Usage</h2>

<div align="center">

<p><b>🔌 连接串口 · Serial</b>：<code>端口</code> → <code>串口</code> → 选择串口号与波特率（按 <kbd>e</kbd> 自定义）→ <code>连接</code></p>
<p><b>🌐 连接网络 · Network</b>：<code>端口</code> → <code>网络</code> → 选择协议并填写主机端口 → <code>连接</code></p>

</div>

---

<a id="settings"></a>
<h2 align="center">⚙️ 常用设置 · Settings</h2>

<div align="center">

| 选项 · Setting | 说明 · Description |
| :--- | :--- |
| **字符编码 · Charset** | 切换 `UTF-8`、`GBK` 等编码 · Switch encoding (`UTF-8`, `GBK`, etc.) |
| **发送新行 · Newline** | 切换发送附加换行符 · Line ending appended on send (`\r\n` / `\n` / `\r`) |
| **显示时间 · Timestamp** | 在收到的数据前加上时间戳 · Prepend timestamps to received data |
| **本地回显 · Local Echo** | 在屏幕上显示本地敲入的字符 · Echo typed characters locally |
| **自动重连 · Auto Reconnect** | 串口重插或网络断开后自动重连 · Reconnect automatically on drop |
| **显示输入框 · Input Box** | 隐藏或显示底部输入区 · Show or hide the bottom input area |
| **保存到文件 · Save Log** | 选择文件持续记录收发内容 · Log session traffic to a file |
| **循环发送 · Repeat Send** | 按毫秒间隔重复发送 · Timed repeat send in milliseconds |
| **历史行数 · Scrollback** | 设置终端可回看历史行数 · Maximum scrollback lines (`0` for unlimited) |
| **文件传输 · File Transfer** | 选择 ZMODEM / YMODEM / XMODEM 收发 · Send or receive via X/Y/ZMODEM |
| **终端集成 · Integration** | 添加到 Windows Terminal / VS Code 或移除 · Add or remove terminal profiles |
| **界面语言 · Language** | 自动识别系统语言或手动切换 · Auto-detect or manually switch UI language |

</div>

---

<a id="shortcuts"></a>
<h2 align="center">🖱️ 鼠标操作 · Mouse Controls</h2>

<div align="center">

| 操作 · Action | 说明 · Description |
| :--- | :--- |
| **点击 `收: ... 发: ...` · Click `Rx / Tx`** | 切换累计字节数与实时速率 · Toggle total bytes and live transfer rate |
| **点击中间终端区 · Click Terminal** | 自动收起顶部面板并切入直接输入 · Collapse top panel and focus terminal |
| **左键拖选 / 双击 / 三击 · Drag / Click** | 松开自动复制 / 选词 / 选行 · Auto-copy selection, select word, or select line |
| **鼠标右键 · Right Click** | 粘贴或先复制选中内容再粘贴 · Paste (or copy selection first if any) |
| **拖动输入框上边框 · Drag Border** | 自由调整底部输入框高度 · Resize bottom input box height |

</div>
