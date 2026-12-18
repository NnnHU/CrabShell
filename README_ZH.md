<p align="center">
  <img src="docs/logo.png" alt="CrabShell 蟹壳 Logo" width="96" />
</p>

<h1 align="center">CrabShell（蟹壳）</h1>

<p align="center">
  <strong>轻量、快速、跨平台的 Rust 原生终端与双栏 SFTP 工具。</strong><br/>
  <a href="README.md">English</a> &nbsp;|&nbsp; 简体中文
</p>

---

**CrabShell（蟹壳）** 是一款使用 Rust 编写的轻量级跨平台终端仿真与双栏 SFTP 文件管理桌面软件。它拥有原创的蟹壳视觉识别、现代两层工作台布局、**6 套内置窗口皮肤**（包含默认 **Deep Sea 深海主题** 与中国风 **水墨宣纸 / 松烟夜墨** 皮肤）、完整的 SSH 端口转发与跳板机能力，并支持 `.xts` / `.xsh` 会话文件导入导出，方便从旧工具平滑迁移。

![CrabShell Deep Sea 默认界面](docs/window.png)

<details>
<summary><strong>更多预览：水墨宣纸皮肤 &amp; 双栏 SFTP 文件管理器</strong></summary>

#### 水墨宣纸皮肤（Ink Wash）
![CrabShell 水墨宣纸皮肤](docs/ink_wash.png)

#### 双栏 SFTP 文件管理器
![CrabShell 双栏 SFTP 窗口](docs/files.png)

</details>

---

## 核心功能

- **6 套原创窗口皮肤、8 套终端配色与 15 种界面语言**
  - 内置皮肤：`Deep Sea（默认深色）`、`Coral Slate（浅色）`、`Ink Wash · 水墨宣纸`（宣纸底色 + 朱砂印章红 + 程序化远山墨韵与墨竹）、`Midnight Ink · 松烟夜墨`、`Celadon · 天青瓷`、`Nordic Frost · 极光蓝`。
  - 支持在顶栏右上角、状态栏左下角、`View → Skin` 以及 `Appearance &amp; Options` 可视化色卡中一键切换，并自动联动配套终端配色。
  - 多语言界面（默认 `Auto` 跟随系统语言，支持 `View → Language` 或选项弹窗实时热切换、无需重启）：**English、简体中文、繁體中文、日本語、한국어、Español、Français、Deutsch、Português、Русский、Italiano、Türkçe、Polski、Nederlands、Bahasa Indonesia**。
- **多协议终端支持**
  - 支持本地 PTY 终端、**SSH2**（`russh`）、**独立 SFTP**、**Telnet**（支持 RFC 854 IAC NAWS 窗口尺寸协商）以及 Unix **Serial 串口**（`/dev/tty*` 原始 `termios`）。
  - 完整支持 24 位真彩色、粗体/斜体、中日韩双宽字符、Emoji、无断层制表符、滚回缓冲、鼠标上报、Bracketed Paste 以及 `Ctrl+Click` 点击打开 URL。
- **高效终端工具**
  - 浮层正则搜索栏（`Ctrl+Shift+F`，支持大小写 `Aa`、正则 `.*`、匹配计数与高亮跳转）。
  - 可自定义光标样式（`Block` / `Beam` / `Underline`）与关键词高亮（`ERROR` / `WARN` / `OK` 等）。
  - 自动剥离 ANSI 转义序列的会话日志录制（`File → Start/Stop Logging`，状态栏显示红色 `REC` 徽章）。
  - 支持每会话登录后自动执行 `Startup Cmd`、快捷命令片段栏、向同分屏所有标签广播命令、胶囊标签拖拽重排与分屏分隔线实时拖拽调宽。
- **SSH 隧道、跳板机与工具箱**
  - 支持密码、私钥文件、私钥口令、`ssh-agent`、多步 keyboard-interactive、**SSH Agent Forwarding**（Unix）、**Jump Host 跳板机链式穿透** 以及 **HTTP CONNECT / SOCKS5 代理**。
  - 完整支持 **本地转发（`-L`）、远程转发（`-R`）与动态 SOCKS5 代理（`-D`）**，既可随会话自动开启，也可在左侧 **SSH Tunnels** 活动栏实时启停。
  - 内置 `Tools` 工具箱：一键导入 `~/.ssh/config`、**SSH 密钥生成器**（`Ed25519` / `ECDSA` / `RSA 4096`）、**`known_hosts` 主机密钥管理器**。
- **双栏 SFTP 文件管理器**
  - 复用单连接缓存 `SftpSession` + 128 KB 分块流式传输；支持 `Ctrl`/`Shift` 多选、文件夹递归上传/下载/删除、同名冲突处理（`Resume` 断点续传 / `Overwrite` 覆盖 / `Cancel`）、`Name / Size / Modified / Perms` 列点击排序、`Hide .*` 隐藏文件切换、内联 `chmod` 权限修改、拖拽上传以及远程文件外部编辑保存后自动回传。
- **安全存储与 `.xts` / `.xsh` 迁移兼容**
  - 会话与设置保存在 `~/.config/crabshell/`；密码与口令严格存入系统密钥链（GNOME Keyring / macOS Keychain / Windows 凭据管理器），绝不明文写入配置文件。
  - `File → Import…` / `Export…` 兼容 `.xts` 压缩包、`.xsh` 会话文件、`.qbl` 快捷命令与 CrabShell 原生 `.json`（导出自动写入 ZIP UTF-8 标志位 `0x0800`，确保中文会话名无损往返）。
  - **迁移小贴士**：若从英文区域设置的 Windows 导出 `.xts` 时原文件本身出现 `???` 乱码，建议直接用 7-Zip 将原始 `Sessions` 文件夹打包为 UTF-8 `.zip`（改后缀为 `.xts`）再导入 CrabShell，即可完整保留全部中文名称。

---

## 常用快捷键

| 快捷键 | 功能 |
|---|---|
| `Alt+D` | 聚焦顶栏居中快捷连接框（Omnibox） |
| `Alt+N` / `Alt+P` | 新建会话 / 编辑当前会话属性 |
| `Alt+M` | 展开或收起会话管理器侧栏 |
| `Ctrl+Alt+F` | 打开 / 关闭双栏 SFTP 文件管理窗口 |
| `Ctrl+Shift+F` | 终端内容搜索（支持正则与大小写） |
| `Shift+Alt+N` / `Ctrl+Alt+T` | 新建本地终端标签 / 复制当前终端会话 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 下一个 / 上一个标签页 |
| `Alt+1`..`Alt+9` | 直接切换到第 1–9 个标签页 |
| `Ctrl+Shift+R` / `Alt+C` | 重新连接 / 断开当前连接 |
| `Ctrl+Shift+C` / `Ctrl+Shift+V` | 复制 / 粘贴（macOS 为 `Cmd+C/V`） |
| `Ctrl+Shift++` / `Ctrl+Shift+-` / `Ctrl+Shift+0` | 放大 / 缩小 / 重置终端字号（macOS 为 `Cmd+±`） |
| `Alt+Enter` | 切换全屏模式 |

---

## 下载与构建

### 通过 GitHub Actions 自动编译下载
- 每次推送到 `main` 分支都会自动触发 [.github/workflows/build.yml](.github/workflows/build.yml)，在 **Ubuntu / macOS / Windows** 三端并行执行单元测试与编译，并将成品上传至 **Actions Artifacts** 供直接下载。
- 推送版本标签（如 `git tag v0.1.0 && git push origin v0.1.0`）时，将自动创建 **GitHub Release** 并附带三端压缩安装包。

### 从源码自行构建
需要 **Rust 1.89+**（edition 2024）。

Ubuntu / Debian 先安装图形与加密开发库：
```sh
sudo apt-get update
sudo apt-get install -y libxkbcommon-dev libwayland-dev libx11-dev libx11-xcb-dev \
  libxcb1-dev libgl1-mesa-dev libegl1-mesa-dev libssl-dev pkg-config
```

编译并运行：
```sh
cargo build --release
./target/release/crabshell
```

**可选环境变量**：
- `CRABSHELL_RENDERER=glow|wgpu`：Linux 默认使用低内存的 `glow`（OpenGL，常驻 ~74 MB）并在失败时自动重启切换至 `wgpu`；macOS / Windows 默认使用 `wgpu`。
- `CRABSHELL_METRICS=1`：在标准错误输出每秒帧耗时、吞吐与内存占用。
- `CRABSHELL_KNOWN_HOSTS=/path/to/known_hosts`：覆盖默认的 SSH 主机密钥文件路径。

---

## 运行测试

运行全部单元测试（`crabcore` + `crabshell`）：
```sh
cargo test --release --workspace
```

运行本地真实 OpenSSH `sshd` 集成测试（覆盖 Shell、主机密钥变更拒绝、SFTP 单文件/递归目录/chmod/断点续传以及本地 `-L` 端口转发）：
```sh
tools/sshd-test.sh start
CRABSHELL_SSH_TEST_KEY=/tmp/crabshell-sshd/client_ed25519 \
CRABSHELL_SSH_TEST_USER=$USER \
    cargo test -p crabcore --release --test ssh_local -- --ignored --nocapture
tools/sshd-test.sh stop
```

---

## 目录结构

```text
.
├── Cargo.toml                  # Rust Workspace 配置（开启 thin LTO 与 strip）
├── LICENSE                     # MIT 开源协议
├── README.md / README_ZH.md    # 中英文说明文档
├── .github/workflows/build.yml # 三端 CI 自动编译、测试、打包与 Release 流程
├── core/                       # `crabcore` 核心库（零 GUI 依赖）
│   ├── src/
│   │   ├── terminal/           # alacritty_terminal 封装、按键编码、8 套终端配色
│   │   ├── ssh/                # SFTP 并发/递归传输与 -L/-R/-D 端口转发
│   │   ├── ssh.rs              # russh 客户端、跳板机、代理、Agent 转发与 known_hosts
│   │   ├── net.rs              # Telnet（RFC 854）与 Unix 串口（termios）
│   │   ├── pty.rs              # 本地 PTY 后端（portable-pty）
│   │   └── output.rs           # 异步输出缓冲
│   └── tests/ssh_local.rs      # 真实本地 sshd 集成测试
├── app/                        # `crabshell` 桌面图形应用（eframe/egui）
│   ├── assets/                 # 内嵌蟹壳图标 & JetBrains Mono 字体（OFL 1.1）
│   └── src/                    # 工作台界面、6 套皮肤、SFTP 面板、导入导出与 SSH 工具
├── docs/                       # 项目 Logo 与脱敏界面截图
└── tools/                      # 本地测试 sshd 与 Xephyr 界面验证辅助脚本
```

---

## 已知限制

- **暂未实现**：FTP / FTPS、ZMODEM（`rz`/`sz`）、Kerberos / FIDO2 登录、旧版 SCP、Windows COM 串口以及 Windows OpenSSH Named Pipe Agent 转发。
- **平台实测说明**：所有图形界面与真实 SSH/SFTP/隧道流程均已在 Ubuntu Linux 上完整验证；macOS 与 Windows 端目前通过 GitHub Actions 自动编译构建，尚未在实机上验证图形界面细节。

---

## 开源协议与免责声明

- 本项目基于 [MIT License](LICENSE) 开源；内置 `JetBrains Mono` 字体遵循 [SIL Open Font License 1.1](app/assets/fonts/OFL.txt)。
- **免责声明**：CrabShell 为独立开源项目，与 NetSarang Computer, Inc. 无任何关联、背书或赞助关系。Xshell 与 Xftp 为其各自所有者的注册商标；对 `.xts` / `.xsh` 文件格式的导入导出支持仅用于方便用户迁移自身数据。
