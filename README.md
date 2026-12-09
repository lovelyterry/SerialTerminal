<div align="center">

<h1>Serial Terminal</h1>

<p><strong>集串口登录 TTY、SSH / Telnet / WebSocket / TCP / UDP 网络连接与 X/Y/ZMODEM 文件传输于一体的跨平台终端工具</strong></p>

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
  <a href="https://github.com/lovelyterry/SerialTerminal/releases"><img src="https://img.shields.io/badge/⬇️_下载最新版本-Releases-2ea44f?style=for-the-badge" alt="Download"></a>
</p>

<p>
  <a href="#preview">界面预览</a> &nbsp;·&nbsp;
  <a href="#features">功能介绍</a> &nbsp;·&nbsp;
  <a href="#usage">使用说明</a> &nbsp;·&nbsp;
  <a href="#settings">常用设置</a> &nbsp;·&nbsp;
  <a href="#shortcuts">鼠标操作</a>
</p>

</div>

---

<a id="preview"></a>
<h2 align="center">📸 界面预览</h2>

<div align="center">
  <p>
    <img src="assert/ScreenShot_599.png" alt="端口配置" width="100%"><br>
    <b>端口配置</b>
  </p>
  <p>
    <img src="assert/ScreenShot_526.png" alt="设置面板" width="100%"><br>
    <b>设置面板</b>
  </p>
</div>

---

<a id="features"></a>
<h2 align="center">✨ 功能介绍</h2>

<div align="center">

<p>单文件免安装，支持在 <b>Windows Terminal</b>、<b>VS Code</b> 及 <b>Linux / macOS</b> 终端中运行。</p>

<p><b>🔌 串口登录 TTY</b>：自动识别串口，支持自定义波特率、流控与断线重连</p>
<p><b>🌐 网络终端</b>：支持 SSH / Telnet / WS / TCP / UDP</p>
<p><b>📁 文件传输</b>：系统文件框选文件收发，顶部实时进度条</p>
<p><b>🔍 搜索与过滤</b>：支持高亮、正则 <code>.*</code>、大小写 <code>Aa</code> 与过滤模式</p>
<p><b>🧩 终端集成</b>：一键集成到 Windows Terminal / VS Code</p>
<p><b>🎨 编码与辅助</b>：支持 UTF-8 / GBK、时间戳、日志保存与循环发送</p>

</div>

---

<a id="usage"></a>
<h2 align="center">📖 使用说明</h2>

<div align="center">

<p><b>🔌 连接串口</b>：<code>端口</code> → <code>串口</code> → 选择串口号与波特率 → <code>连接</code></p>
<p><b>🌐 连接网络</b>：<code>端口</code> → <code>网络</code> → 选择协议并填写主机端口 → <code>连接</code></p>

</div>

---

<a id="settings"></a>
<h2 align="center">⚙️ 常用设置</h2>

<div align="center">

<p><b>字符编码</b>：切换 <code>UTF-8</code> / <code>GBK</code> 等编码</p>
<p><b>发送新行</b>：切换发送附加换行符</p>
<p><b>显示时间</b>：在收到的数据前加上时间戳</p>
<p><b>本地回显</b>：在屏幕上显示本地敲入的字符</p>
<p><b>自动重连</b>：串口重插或网络断开后自动重连</p>
<p><b>显示输入框</b>：隐藏或显示底部输入区</p>
<p><b>保存到文件</b>：选择文件持续记录收发内容</p>
<p><b>循环发送</b>：按毫秒间隔定时重复发送</p>
<p><b>历史行数</b>：设置终端可回看历史行数</p>
<p><b>文件传输</b>：选择 ZMODEM / YMODEM / XMODEM 收发</p>
<p><b>Windows Terminal</b>：集成到 Windows Terminal 或卸载</p>
<p><b>VS Code</b>：集成到 VS Code 或卸载</p>
<p><b>界面语言</b>：自动识别系统语言或手动切换</p>
<p><b>检查更新</b>：检查新版本并自动下载替换</p>

</div>

---

<a id="shortcuts"></a>
<h2 align="center">🖱️ 鼠标操作</h2>

<div align="center">

<p><b>点击 <code>收: ... 发: ...</code></b>：切换累计字节数与实时速率</p>
<p><b>点击中间终端区</b>：自动收起顶部面板并切入直接输入</p>
<p><b>左键拖选 / 双击 / 三击</b>：自动复制 / 选词 / 选行</p>
<p><b>鼠标右键</b>：粘贴（有选中内容时先复制）</p>
<p><b>拖动输入框上边框</b>：调整底部输入框高度</p>

</div>
