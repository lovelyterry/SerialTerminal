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

<p align="center">单文件免安装，支持在 <b>Windows Terminal</b>、<b>VS Code</b> 及 <b>Linux / macOS</b> 终端中运行。</p>

<table width="100%">
  <thead>
    <tr>
      <th width="30%" align="left">功能</th>
      <th width="70%" align="left">说明</th>
    </tr>
  </thead>
  <tbody>
    <tr><td><b>🔌 串口登录 TTY</b></td><td>自动识别串口，支持自定义波特率、流控与断线重连</td></tr>
    <tr><td><b>🌐 网络终端</b></td><td>支持 SSH / Telnet / WS / TCP / UDP</td></tr>
    <tr><td><b>📁 文件传输</b></td><td>系统文件框选文件收发，顶部实时进度条</td></tr>
    <tr><td><b>🔍 搜索与过滤</b></td><td>支持高亮、正则 <code>.*</code>、大小写 <code>Aa</code> 与过滤模式</td></tr>
    <tr><td><b>🧩 终端集成</b></td><td>「设置」内一键添加或移除 Windows Terminal / VS Code</td></tr>
    <tr><td><b>🎨 编码与辅助</b></td><td>支持 UTF-8 / GBK、时间戳、日志保存与循环发送</td></tr>
  </tbody>
</table>

---

<a id="usage"></a>
<h2 align="center">📖 使用说明</h2>

<table width="100%">
  <thead>
    <tr>
      <th width="30%" align="left">方式</th>
      <th width="70%" align="left">操作流程</th>
    </tr>
  </thead>
  <tbody>
    <tr><td><b>🔌 连接串口</b></td><td><code>端口</code> → <code>串口</code> → 选择串口号与波特率 → <code>连接</code></td></tr>
    <tr><td><b>🌐 连接网络</b></td><td><code>端口</code> → <code>网络</code> → 选择协议并填写主机端口 → <code>连接</code></td></tr>
  </tbody>
</table>

---

<a id="settings"></a>
<h2 align="center">⚙️ 常用设置</h2>

<table width="100%">
  <thead>
    <tr>
      <th width="30%" align="left">选项</th>
      <th width="70%" align="left">说明</th>
    </tr>
  </thead>
  <tbody>
    <tr><td><b>字符编码</b></td><td>切换 <code>UTF-8</code> / <code>GBK</code> 等编码</td></tr>
    <tr><td><b>发送新行</b></td><td>切换发送附加换行符</td></tr>
    <tr><td><b>显示时间</b></td><td>在收到的数据前加上时间戳</td></tr>
    <tr><td><b>本地回显</b></td><td>在屏幕上显示本地敲入的字符</td></tr>
    <tr><td><b>自动重连</b></td><td>串口重插或网络断开后自动重连</td></tr>
    <tr><td><b>显示输入框</b></td><td>隐藏或显示底部输入区</td></tr>
    <tr><td><b>保存到文件</b></td><td>选择文件持续记录收发内容</td></tr>
    <tr><td><b>循环发送</b></td><td>按毫秒间隔定时重复发送</td></tr>
    <tr><td><b>历史行数</b></td><td>设置终端可回看历史行数</td></tr>
    <tr><td><b>文件传输</b></td><td>选择 ZMODEM / YMODEM / XMODEM 收发</td></tr>
    <tr><td><b>Windows Terminal</b></td><td>集成到 Windows Terminal 或卸载</td></tr>
    <tr><td><b>VS Code</b></td><td>集成到 VS Code 或卸载</td></tr>
    <tr><td><b>界面语言</b></td><td>自动识别系统语言或手动切换</td></tr>
    <tr><td><b>检查更新</b></td><td>检查新版本并自动下载替换</td></tr>
  </tbody>
</table>

---

<a id="shortcuts"></a>
<h2 align="center">🖱️ 鼠标操作</h2>

<table width="100%">
  <thead>
    <tr>
      <th width="30%" align="left">操作</th>
      <th width="70%" align="left">说明</th>
    </tr>
  </thead>
  <tbody>
    <tr><td><b>点击 <code>收: ... 发: ...</code></b></td><td>切换累计字节数与实时速率</td></tr>
    <tr><td><b>点击中间终端区</b></td><td>自动收起顶部面板并切入直接输入</td></tr>
    <tr><td><b>左键拖选 / 双击 / 三击</b></td><td>自动复制 / 选词 / 选行</td></tr>
    <tr><td><b>鼠标右键</b></td><td>粘贴（有选中内容时先复制）</td></tr>
    <tr><td><b>拖动输入框上边框</b></td><td>调整底部输入框高度</td></tr>
  </tbody>
</table>
