<div align="center">

<h1>Serial Terminal</h1>

<p>
  <h3>Cross-Platform Serial &amp; Network Terminal Assistant</h3>
  <strong>直接在终端里使用的串口与网络调试工具，支持添加到 Windows Terminal 和 VS Code 标签页</strong>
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
  <a href="#shortcuts">鼠标操作 Mouse</a>
</p>

</div>

---

<a id="preview"></a>
<h2 align="center">📸 界面预览<br><sub>Preview</sub></h2>

<div align="center">
  <p>
    <img src="docs/images/port-panel.png" alt="端口配置界面 / Port Settings" width="100%"><br>
    <b>端口配置</b><br><sub>Port &amp; Connection</sub>
  </p>
  <p>
    <img src="docs/images/settings-panel.png" alt="设置面板 / General Settings" width="100%"><br>
    <b>设置面板</b><br><sub>Settings &amp; Integration</sub>
  </p>
</div>

---

<a id="features"></a>
<h2 align="center">✨ 功能介绍<br><sub>Features</sub></h2>

<p align="center">
  单文件免安装，支持在 <b>Windows Terminal</b>、<b>VS Code</b> 及 <b>Linux / macOS</b> 终端中直接运行。<br>
  <sub>A single standalone binary that runs directly in Windows Terminal, VS Code, or any Linux / macOS terminal.</sub>
</p>

<table width="100%">
  <tr>
    <td width="50%" valign="top">
      <h4>🔌 串口调试<br><sub>Serial Debug</sub></h4>
      自动识别可用串口，支持自定义波特率、数据位、校验位、停止位、流控和断线自动重连。<br>
          <sub>Auto-detects serial ports with custom baud rates, framing, flow control, and auto-reconnect.</sub>
    </td>
    <td width="50%" valign="top">
      <h4>🌐 网络调试<br><sub>Network Protocols</sub></h4>
      支持 <b>SSH</b>、<b>Telnet</b>、<b>WS/WSS</b>、<b>TCP</b> 和 <b>UDP</b>。<br>
      <sub>Supports SSH, Telnet, WS/WSS, TCP, and UDP.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h4>📁 文件传输<br><sub>X / Y / ZMODEM</sub></h4>
      通过系统文件框选文件收发；对端发起 ZMODEM 时自动弹窗接收，顶部显示进度条与取消按钮。<br>
      <sub>Native file dialogs for X/Y/ZMODEM, auto-receive popup for ZMODEM, and a top progress bar with cancel button.</sub>
    </td>
    <td width="50%" valign="top">
      <h4>🔍 搜索与过滤<br><sub>Search &amp; Filter</sub></h4>
      支持关键字高亮、正则 <code>.*</code>、区分大小写 <code>Aa</code>，以及只看命中行的<b>过滤模式</b>。<br>
      <sub>Keyword highlighting, regex <code>.*</code>, case sensitivity <code>Aa</code>, and Filter mode for matching lines only.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h4>🧩 终端标签页集成<br><sub>Terminal Integration</sub></h4>
      在「设置」里可直接把程序添加到 <b>Windows Terminal</b> 或 <b>VS Code</b>，不用手动改 JSON 配置。<br>
      <sub>Add or remove Serial Terminal in Windows Terminal and VS Code directly from Settings—no JSON editing needed.</sub>
    </td>
    <td width="50%" valign="top">
      <h4>🎨 编码与辅助<br><sub>Encoding &amp; Utilities</sub></h4>
      支持 <b>UTF-8 / GBK</b> 切换、时间戳、保存日志、定时循环发送、多语言界面和收发速率统计。<br>
      <sub>UTF-8 / GBK encoding, timestamps, log saving, timed repeat send, multi-language UI, and live transfer stats.</sub>
    </td>
  </tr>
</table>

---

<a id="usage"></a>
<h2 align="center">📖 使用说明<br><sub>Usage</sub></h2>

<table width="100%">
  <tr>
    <td width="50%" valign="top">
      <h4>🔌 连接串口<br><sub>Serial</sub></h4>
      <ol>
        <li>点击 <b>端口</b>，连接方式选择 <b>串口</b>。</li>
        <li>选择 <b>串口号</b> 与 <b>波特率</b>，选中波特率按 <kbd>e</kbd> 可自定义。</li>
        <li>点击底部 <b>连接</b> 开始通信。<br><sub>Click <b>Port</b> → <b>Serial</b> → pick port &amp; baud rate → <b>Connect</b>.</sub></li>
      </ol>
    </td>
    <td width="50%" valign="top">
      <h4>🌐 连接网络<br><sub>Network</sub></h4>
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
<h2 align="center">⚙️ 常用设置<br><sub>Settings</sub></h2>

<table width="100%">
  <thead>
    <tr>
      <th width="34%" align="left">选项<br><sub>Setting</sub></th>
      <th width="66%" align="left">说明<br><sub>Description</sub></th>
    </tr>
  </thead>
  <tbody>
    <tr><td><b>字符编码</b><br><sub>Charset</sub></td><td>切换 <code>UTF-8</code>、<code>GBK</code> 等编码<br><sub>Switch encoding</sub></td></tr>
    <tr><td><b>发送新行</b><br><sub>Newline</sub></td><td>切换发送附加换行符<br><sub>Line ending appended on send</sub></td></tr>
    <tr><td><b>显示时间</b><br><sub>Timestamp</sub></td><td>在收到的数据前加上时间戳<br><sub>Prepend timestamps to received data</sub></td></tr>
    <tr><td><b>本地回显</b><br><sub>Local Echo</sub></td><td>在屏幕上显示本地敲入的字符<br><sub>Echo typed characters locally</sub></td></tr>
    <tr><td><b>自动重连</b><br><sub>Auto Reconnect</sub></td><td>串口重插或网络断开后自动重连<br><sub>Reconnect automatically on drop</sub></td></tr>
    <tr><td><b>显示输入框</b><br><sub>Input Box</sub></td><td>隐藏/显示底部输入区<br><sub>Show or hide the bottom input area</sub></td></tr>
    <tr><td><b>保存到文件</b><br><sub>Save Log</sub></td><td>选择文件持续记录收发内容<br><sub>Log session traffic to a file</sub></td></tr>
    <tr><td><b>循环发送</b><br><sub>Repeat Send</sub></td><td>按毫秒间隔重复发送<br><sub>Timed repeat send in ms</sub></td></tr>
    <tr><td><b>历史行数</b><br><sub>Scrollback</sub></td><td>设置终端可回看历史行数<br><sub>Max scrollback lines</sub></td></tr>
    <tr><td><b>文件传输</b><br><sub>File Transfer</sub></td><td>选择 ZMODEM / YMODEM / XMODEM 收发<br><sub>Send/receive via X/Y/ZMODEM</sub></td></tr>
    <tr><td><b>终端集成</b><br><sub>Integration</sub></td><td>添加到 Windows Terminal / VS Code 或移除<br><sub>Add/remove terminal profiles</sub></td></tr>
    <tr><td><b>界面语言</b><br><sub>Language</sub></td><td>自动识别系统语言或手动切换<br><sub>Auto-detect or manually switch UI language</sub></td></tr>
  </tbody>
</table>

---

<a id="shortcuts"></a>
<h2 align="center">🖱️ 鼠标操作<br><sub>Mouse Controls</sub></h2>

<table width="100%">
  <thead>
    <tr>
      <th width="34%" align="left">操作<br><sub>Action</sub></th>
      <th width="66%" align="left">说明<br><sub>Description</sub></th>
    </tr>
  </thead>
  <tbody>
    <tr><td><b>点击 <code>收: ... 发: ...</code></b><br><sub>Click <code>Rx / Tx</code></sub></td><td>切换累计字节数 / 实时速率<br><sub>Toggle total bytes / live rate</sub></td></tr>
    <tr><td><b>点击中间终端区</b><br><sub>Click Terminal</sub></td><td>自动收起顶部面板并切入直接输入<br><sub>Collapse panel &amp; focus terminal</sub></td></tr>
    <tr><td><b>左键拖选 / 双击 / 三击</b><br><sub>Drag / Double / Triple Click</sub></td><td>松开自动复制 / 选词 / 选行<br><sub>Auto-copy / select word / select line</sub></td></tr>
    <tr><td><b>鼠标右键</b><br><sub>Right Click</sub></td><td>粘贴<br><sub>Paste</sub></td></tr>
    <tr><td><b>拖动输入框上边框</b><br><sub>Drag Border</sub></td><td>调整输入框高度<br><sub>Resize bottom input box height</sub></td></tr>
  </tbody>
</table>
