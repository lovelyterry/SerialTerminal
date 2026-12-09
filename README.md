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

<div align="center">

| 功能 | 说明 |
| :--- | :--- |
| **🔌 串口登录 TTY** | 自动识别串口，支持自定义波特率、流控与断线重连 |
| **🌐 网络终端** | 支持 SSH / Telnet / WS / TCP / UDP |
| **📁 文件传输** | 系统文件框选文件收发，顶部实时进度条 |
| **🔍 搜索与过滤** | 支持高亮、正则 `.*`、大小写 `Aa` 与过滤模式 |
| **🧩 终端集成** | 「设置」内一键添加或移除 Windows Terminal / VS Code |
| **🎨 编码与辅助** | 支持 UTF-8 / GBK、时间戳、日志保存与循环发送 |

</div>

---

<a id="usage"></a>
<h2 align="center">📖 使用说明</h2>

<div align="center">

| 方式 | 操作流程 |
| :--- | :--- |
| **🔌 连接串口** | `端口` → `串口` → 选择串口号与波特率 → `连接` |
| **🌐 连接网络** | `端口` → `网络` → 选择协议并填写主机端口 → `连接` |

</div>

---

<a id="settings"></a>
<h2 align="center">⚙️ 常用设置</h2>

<div align="center">

| 选项 | 说明 |
| :--- | :--- |
| **字符编码** | 切换 `UTF-8` / `GBK` 等编码 |
| **发送新行** | 切换发送附加换行符 |
| **显示时间** | 在收到的数据前加上时间戳 |
| **本地回显** | 在屏幕上显示本地敲入的字符 |
| **自动重连** | 串口重插或网络断开后自动重连 |
| **显示输入框** | 隐藏或显示底部输入区 |
| **保存到文件** | 选择文件持续记录收发内容 |
| **循环发送** | 按毫秒间隔定时重复发送 |
| **历史行数** | 设置终端可回看历史行数 |
| **文件传输** | 选择 ZMODEM / YMODEM / XMODEM 收发 |
| **Windows Terminal** | 集成到 Windows Terminal 或卸载 |
| **VS Code** | 集成到 VS Code 或卸载 |
| **界面语言** | 自动识别系统语言或手动切换 |
| **检查更新** | 检查新版本并自动下载替换 |

</div>

---

<a id="shortcuts"></a>
<h2 align="center">🖱️ 鼠标操作</h2>

<div align="center">

| 操作 | 说明 |
| :--- | :--- |
| **点击 `收: ... 发: ...`** | 切换累计字节数与实时速率 |
| **点击中间终端区** | 自动收起顶部面板并切入直接输入 |
| **左键拖选 / 双击 / 三击** | 自动复制 / 选词 / 选行 |
| **鼠标右键** | 粘贴（有选中内容时先复制） |
| **拖动输入框上边框** | 调整底部输入框高度 |

</div>
