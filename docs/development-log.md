# 开发记录

各模块的范围和验收标准见 [开发计划](development-plan.md)。

## 2026-12-16 · 模块 1 · Windows 工程与欢迎窗口

**已完成，待用户确认。**

### 交付内容

- 初始化单个 Rust 二进制工程，接入 `gpui-fast` 和 `gpui-fast-platform` 0.1.23，生成 `Cargo.lock`。
- 创建中文欢迎窗口，使用原生 Windows 标题栏。窗口标题暂定为“安装向导”，初始客户区为 640 × 380 逻辑像素。
- 欢迎页提供“关闭”按钮，支持鼠标点击和 Enter。窗口关闭后，应用进程正常退出。

### 验证结果

- 在 Windows 11 x64（内部版本 26300）上使用 Rust 1.100.1 和 MSVC 构建，`cargo build --locked` 通过。
- `cargo fmt -- --check` 和 `cargo clippy --all-targets --all-features --locked -- -D warnings` 通过。
- 在 125% 显示缩放下检查窗口截图，中文和按钮正常呈现。分别通过按钮点击、Enter 和标题栏关闭操作退出，三次退出码均为 `0`。

### 运行方式

可双击已构建的 `target\debug\install-rs.exe` 查看预览。在 Visual Studio 的 x64 开发者 PowerShell 中，也可从仓库根目录启动。

```powershell
cargo run --locked
```

### 下一模块

待确认后进入模块 2“安装向导与页面状态”，用模拟任务串起安装选项、进度、成功及失败流程。

## 2026-12-16 · 模块 1 · 自绘标题栏与欢迎页调整

**已完成，待用户确认。**

- 将标题栏改为 GPUI 自绘。左侧留白区域可拖动窗口，右上角提供最小化和关闭按钮。
- 从用户提供的 Lark 8.11.11 安装包中读取界面资源，参考其浅色背景、居中布局和紧凑的窗口控件。新版采用浅蓝渐变、独立的安装盒插画和居中的主按钮，客户区尺寸为 600 × 420 逻辑像素。
- 插画使用内置 ImageGen 生成并嵌入程序。[插画资源](../assets/welcome.png)

### 验证结果

- 在 Windows 11 x64、125% 显示缩放下检查实际窗口，确认自绘控件与欢迎页内容正常呈现。
- 实测鼠标拖动窗口、最小化及恢复。点击标题栏关闭、点击欢迎页“关闭”及按 Enter 均正常退出，退出码为 `0`。
- 格式检查、锁定依赖的构建以及 Clippy 检查均通过。本轮使用独立构建目录避开原目录中的 DLL 链接错误，预览程序位于 `target\ui-preview\debug\install-rs.exe`。

### 运行方式

可双击预览程序，也可在 Visual Studio 的 x64 开发者 PowerShell 中从仓库根目录启动。

```powershell
cargo run --locked --target-dir target/ui-preview
```

<details>
<summary>插画生成和修订提示词</summary>

> Create a square, standalone 3D hero illustration for a refined Windows installation wizard. Center a compact frosted-glass software package with rounded edges and a single cobalt-to-periwinkle downward arrow suspended above it. Use a three-quarter studio view, pale ice-blue surfaces, crisp silhouettes, subtle lavender reflections, and a soft contained contact shadow. Keep the subject within the central 80 percent of the square and legible at 176 pixels. Use a genuinely transparent backdrop. No text, logos, UI chrome, ornaments, or branding.

> Make one isolated edit to this illustration. Remove all four blue panels from the front of the frosted glass package. Reconstruct a smooth, completely blank package face with the original subtle icy-blue and lavender lighting. Keep the cobalt arrow, package shape and camera angle, contact shadow, central framing, and genuine transparent background. The blank face has no text, symbols, badges, windows, or brand marks.

</details>

本轮结束后等待确认，再进入模块 2“安装向导与页面状态”。

## 2026-12-16 · 模块 1 · 迁移到 Windows 原生 GUI

**已通过用户验收。**

- 从工程和锁文件移除 `gpui-fast` 及其依赖。Rust 侧只直接依赖 Microsoft 的 `windows` API 绑定。
- 用 Win32 管理窗口、原生按钮、输入和 DPI，用 GDI+ 绘制渐变、中文字、嵌入式插画与自绘控件。
- 标题栏通过 Windows 的窗口命中测试支持拖动。右上角的最小化和关闭、欢迎页关闭按钮以及 Tab 和 Enter 均可操作。

### 构建体积

| 构建 | `.exe` 字节 | 大小 |
| --- | ---: | ---: |
| 迁移前的 GPUI 调试版 | 36,048,896 | 34.38 MiB |
| Win32 调试版 | 1,120,256 | 1.07 MiB |
| Win32 发布版（静态链接 MSVC CRT） | 1,115,136 | 1.06 MiB |

两份调试版均内嵌同一插画。迁移后调试版体积减少约 96.9%。使用 `dumpbin /dependents` 确认上述发布版只导入 Windows 系统 DLL。

### 验证结果

- `cargo fmt -- --check`、Clippy、锁定依赖的调试构建和发布构建均通过。
- 在 Windows 11 x64、125% 显示缩放下运行发布版，确认 750 × 525 像素客户区正常绘制。实测标题栏拖动、最小化及恢复、两个关闭按钮和 Tab 焦点切换，按 Enter 正常退出。

### 运行方式

在 Visual Studio 的 x64 开发者 PowerShell 中，从仓库根目录启动预览。

```powershell
cargo run --locked --target-dir target/native-preview
```

本轮发布版位于 `target\native-preview\release\install-rs.exe`，可双击运行。使用以下命令复现带静态 CRT 的构建。

```powershell
cargo rustc --release --locked --target-dir target/native-preview -- -C target-feature=+crt-static
```

用户验收后进入模块 2“安装向导与页面状态”。

## 2026-12-16 · 模块 2 · 安装向导与页面状态

**已完成，待用户确认。**

### 交付内容

- 串起欢迎页、安装选项、安装进度和结果页。选项页可选择模拟成功或模拟失败，也可返回欢迎页。
- 模拟安装期间显示进度和百分比，可随时取消。失败或取消后可返回选项，切换结果并重新开始。
- 每次模拟任务有独立的 Win32 计时器编号。取消和重试时校验编号，避免消息队列中的旧计时消息改变当前页面。[Win32 计时器说明](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-killtimer)

### 验证结果

- 五项状态测试通过，覆盖返回、成功、失败重试、取消后收到旧计时消息和计时器启动失败。
- 在 Windows 11 x64、125% 显示缩放下实测页面切换、Tab 与 Enter、模拟进度、取消、失败后重试成功，以及进行中通过标题栏关闭。窗口拖动和最小化恢复通过回归验证。
- 格式检查、Clippy 和发布构建通过。带静态 MSVC CRT 的发布版约 1.08 MiB。

### 运行方式

双击 `target\wizard-preview\release\install-rs.exe` 预览。也可在 Visual Studio 的 x64 开发者 PowerShell 中从仓库根目录启动。

```powershell
cargo run --locked --target-dir target/wizard-preview
```

使用以下命令复现带静态 CRT 的发布版。

```powershell
cargo rustc --release --locked --target-dir target/wizard-preview -- -C target-feature=+crt-static
```

待用户确认后进入模块 3“安装选项与目录”。

## 2026-12-16 · 模块 2 · 进度页和取消确认调整

**已通过用户验收。**

- 进度条移至窗口底部，左右各留 16 逻辑像素，距底边 14 逻辑像素。百分比显示在进度条上方，进度页移除「取消」按钮。
- 安装期间点击右上角关闭按钮或触发系统关闭操作，弹出「是否要取消安装？」确认框。提示期间暂停模拟进度。选择「否」从原进度继续，选择「是」进入已取消页，可返回选项重试。
- 六项状态测试、Clippy 和发布构建通过。在 Windows 11 x64、125% 缩放下实测两种确认选项、取消后重试和欢迎页关闭。

更新后的预览程序位于 `target\wizard-preview\release\install-rs.exe`。

## 2026-12-16 · 模块 3 · 安装选项与目录

**已通过用户验收。**

### 交付内容

- 安装选项页提供可编辑的安装目录，默认取当前用户的 `%LOCALAPPDATA%\InstallRs`。通过「浏览」可在 Windows 文件夹选择器中选取目录。[Windows 已知文件夹](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/nf-shlobj_core-shgetknownfolderpath) · [Windows 文件夹选择器](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nn-shobjidl_core-ifileopendialog)
- 点击「开始安装」时检查绝对路径、非法字符、保留名称和目录层级。已有文件不能作为安装目录，现有目录下的新子目录可以作为目标。校验失败会在输入框下方提示并将焦点移回输入框。[Windows 路径命名规则](https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file)
- 取消浏览、返回欢迎页和取消模拟安装后重试时，已输入或选中的目录会保留。

### 验证结果

- 11 项 Rust 测试、格式检查、Clippy 和发布构建均通过。
- 在 Windows 11 x64、200% 显示缩放下实测默认目录、Tab 导航、相对路径与已有文件的错误提示、中文及空格目录的浏览与修改，以及返回和重试后的目录保留。
- 用尚未创建的中文子目录完成模拟安装，验证了预检能够接受有效上级目录下的新目标。

### 运行方式

双击 `target\directory-preview\release\install-rs.exe` 启动安装向导。在 Visual Studio 的 x64 开发者 PowerShell 中可用以下命令复现静态 CRT 发布版。

```powershell
cargo rustc --release --locked --target-dir target/directory-preview -- -C target-feature=+crt-static
```

待用户确认后进入模块 4“文件安装与失败处理”。

## 2026-12-16 · 模块 3 · 完成页选项补充

**已通过用户验收。**

- 安装成功页以并排的复选框和文字显示「创建快捷方式」和「开机自启动」。两项默认不勾选，可独立选择。
- 点击「完成」时，向导将勾选状态纳入完成结果。第 5 模块根据这些选择创建快捷方式和配置开机自启动。
- 12 项 Rust 测试、格式检查、Clippy 和发布构建通过。在 Windows 11 x64、200% 缩放下实测完成页的默认状态、鼠标及键盘操作和点击「完成」退出，并检查了失败和取消页面。
- 样式调整后，在 Windows 上验证默认、悬停和勾选时的底色均与页面一致。点击文字或方框，以及用 Tab 聚焦后按空格，均可切换勾选状态。

更新后的预览程序位于 `target\directory-preview\release\install-rs.exe`。

## 2026-12-16 · 模块 4 · 文件安装与失败处理

**已通过用户验收。**

### 交付内容

- 后台任务按块写入内置示例包，进度按实际写入的字节数更新。写完并保存后通过同目录重命名将整个包移入「示例包」子目录，包含 `使用说明.txt` 和 `资源\欢迎.png`。[Win32 MoveFileW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefilew)
- 安装时点右上角关闭或触发系统关闭，会弹出取消确认。选择「否」继续写入，选择「是」等待清理后显示已取消。如果清理遇到系统错误，结果页会提示检查安装目录。
- 同名冲突会保留原有文件并提供失败原因。失败或取消时只清理本次创建的文件及空目录，原先选择的安装目录可在返回后修改或重试。

### 验证结果

- 14 项 Rust 测试、格式检查、Clippy 和静态 CRT 发布构建通过。新增测试覆盖完整文件安装、写入后的取消清理、提交时的同名冲突和并发安装。
- 在 Windows 11 x64 实测标题栏确认取消、拒绝系统关闭后继续、同名冲突及更换目录重试。已核对中文及空格路径下的文件 SHA-256，并检查原有文件和已安装的示例包。

### 运行方式

双击 `target\install-preview\release\install-rs.exe`。示例包体积较小，安装进度页会随实际写入完成而切换。可选择一个新目录验收成功流程，再选同一目录验收冲突和重试。

```powershell
cargo rustc --release --locked --target-dir target/install-preview -- -C target-feature=+crt-static
```

待用户确认后进入模块 5“Windows 集成”。

## 2026-12-16 · 模块 4 · 安装目录提示调整

**已通过用户验收。**

- 安装目录无效、无法使用或出现同名示例包时，在安装选项页弹出原因。关闭提示后保留原路径，并将焦点移回目录输入框。
- 15 项 Rust 测试、格式检查、Clippy 和发布构建通过。Windows 实测相对路径、选中已有文件、同名目录冲突和更换目录后成功安装。

更新后的预览程序位于 `target\install-preview\release\install-rs.exe`。

## 2026-12-16 · 模块 5 · Windows 集成

**已通过用户验收。**

### 交付内容

- 按当前 Windows 用户权限安装。完成页勾选「创建快捷方式」或「开机自启动」后，点击「完成」会分别写入当前用户的桌面或启动文件夹。两个入口均通过已安装的示例程序打开说明文件，自启动在当前用户登录时触发。[Windows Shell 快捷方式](https://learn.microsoft.com/en-us/windows/win32/shell/links) · [Windows 启动应用](https://support.microsoft.com/en-us/windows/experience/startup-boot/configure-startup-applications-in-windows)
- 文件安装完成时在当前用户的 `Uninstall` 注册表路径登记「InstallRs 示例」。确认卸载后清理本次创建的入口和示例文件，保留用户添加的文件。各次安装使用独立标识和登记项。
- 安装时写入卸载登记失败会清理本次文件。完成页配置入口失败时会显示原因，可调整选项后重试。

### 验证结果

- 17 项 Rust 测试、格式检查、Clippy 和静态 CRT 发布构建通过，覆盖链接冲突、重复配置、卸载登记失败回滚和用户文件保留。
- 用隔离的文件夹和注册表路径完成 Windows 界面验证。核对了默认选择、同时勾选两项、取消卸载、确认卸载，以及快捷方式、卸载登记和临时卸载程序的清理。实际系统设置列表与重新登录后的启动将在第 6 模块的干净环境验证。

### 运行方式

双击 `target\integration-preview\release\install-rs.exe`，选一个新目录安装示例包。可在 Windows「已安装的应用」中找到「InstallRs 示例」并卸载。

```powershell
cargo rustc --release --locked --target-dir target/integration-preview -- -C target-feature=+crt-static
```

待用户确认后进入模块 6“打包与发布验证”。

## 2026-12-16 · 模块 6 · 打包与发布验证

**发布候选已生成，本机验证通过，独立 Windows 环境验收待完成。**

### 发布包

- 输出位于 `target\distribution`。其中 `InstallRs-0.1.0-windows-x64.exe` 内置示例说明、插画和许可，旁边提供 SHA-256 文件和 MIT 许可副本。示例安装与卸载使用当前用户权限。
- EXE 为 x64 Windows GUI 程序，版本为 0.1.0，大小为 1,400,320 字节。已检查静态 CRT、`asInvoker` 和 Per-Monitor V2 清单、内置许可及 SHA-256。同一工作区重复打包的 EXE 哈希一致。该候选包尚未签名。[Windows 应用清单](https://learn.microsoft.com/en-us/windows/win32/sbscs/application-manifests)

### 构建与发布

在装有 Rust x64 MSVC 工具链、Visual Studio C++ 工具和 Windows SDK 的 x64 开发人员 PowerShell 中，从仓库根目录运行以下命令。本次使用 Rust 1.100.1、Visual Studio 2026 和 Windows SDK 10.0.28000.0。

```powershell
.\scripts\package-windows.ps1
Get-FileHash -Algorithm SHA256 -LiteralPath .\target\distribution\InstallRs-0.1.0-windows-x64.exe
```

版本号取自 Cargo，资源编译后嵌入 EXE，构建使用锁定的依赖。分发时一并提供校验文件与许可副本。

### 验证结果

- 18 项 Rust 测试、格式检查和 Clippy 通过。布局测试覆盖 100%、125%、150% 和 200% 缩放。
- 在 Windows 11 家庭版 26H2 x64（26300.10251）运行从发布目录单独取出的 EXE。实测在 125% 和 200% 显示器之间移动窗口，分别核对了 750 × 525 和 1200 × 840 像素客户区及控件边界。
- 在包含中文、空格和 `&` 的临时路径安装，核对示例内容、已安装程序的哈希和当前用户的卸载登记。Windows「程序和功能」枚举到该登记。运行了已安装的示例启动程序，并实测确认卸载会清理登记和本次文件、保留已有文件。
- 当前机器为 Windows 家庭版，缺少 Windows Sandbox 和可用的独立 Windows 测试机。独立环境验收需要复测从新用户会话安装、两项均勾选、登录触发启动、系统设置应用列表显示和卸载清理。[Windows Sandbox 版本要求](https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/)

## 2026-12-16 · 模块 7 · Windows 10 与 x86 兼容

**两个架构的发布候选已生成，Windows 11 x64 本机验证通过，Windows 10 实机验收待完成。**

- 打包脚本可分别构建 x86 和 x64。x64 是默认目标，指定 `-Architecture x86` 可构建 32 位包。两个 EXE 及各自的 SHA-256 校验文件位于 `target\distribution`。
- 32 位构建按目标指针宽度写入窗口状态。开发、测试和发布构建均声明 `asInvoker`，使向导使用当前用户权限。发布包还嵌入各自的架构与 Windows 10/11 兼容清单。[窗口数据接口](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowlongptrw) · [微软 UAC 说明](https://learn.microsoft.com/en-us/windows/security/application-security/application-control/user-account-control/architecture)
- x86 和 x64 各通过 18 项 Rust 测试和 Clippy 检查。已核对两份 EXE 的架构、静态 CRT、清单及 SHA-256。
- 在 Windows 11 x64 26H2 实测两个发布包的安装、启动、卸载和 125%／200% 跨屏布局。已确认 x86 进程运行在 WOW64 下，当前用户的卸载登记在「程序和功能」中可见，卸载后保留已有文件。[WOW64](https://learn.microsoft.com/en-us/windows/win32/winprog64/running-32-bit-applications)
- Windows 10 22H2 作为验收基线。当前机器缺少 Windows 10 x86 和 x64 测试环境，需要补齐这两种系统的实际安装、启动及卸载验证。

经用户确认，已进入模块 8「国际化与语言配置」。

## 2026-12-17 · 模块 8 · 国际化与语言配置

**已通过用户验收。**

### 交付内容

- x86 和 x64 安装包均内置简体中文和英语。默认读取 Windows 显示语言，也可将 [配置示例](../install-rs.ini.example) 保存为 EXE 同目录的 `install-rs.ini`，通过 `language` 指定语言。[Windows 显示语言 API](https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-getuserdefaultuilanguage)
- 可在安装包同目录的 `locales` 文件夹中添加 UTF-8 翻译，覆盖内置文本或补充语种。缺项使用同语种的内置文本，最终回退到简体中文。键名、占位符和法语配置示例见 [README](../README.md#界面语言)。
- 安装各页、目录错误、取消确认和卸载提示及按钮使用所选语言。安装时保存语言资源供示例程序和卸载程序读取，安装包旁的配置被移走后也可使用。Windows 文件夹选择器的标题和确认按钮由安装器设置，其导航文字使用 Windows 显示语言。[Windows 任务对话框](https://learn.microsoft.com/en-us/windows/win32/api/commctrl/nf-commctrl-taskdialogindirect)

### 验证结果

- x86 和 x64 各通过 22 项 Rust 测试、格式检查和 Clippy。覆盖内置翻译键和占位符、语言回退、保存和恢复语言，以及语言文件被占用时保留卸载入口并可重试。
- 在 Windows 11 x64 实测两种架构的英文安装、目录错误提示、取消确认、示例启动和卸载，以及 125% 和 200% 跨屏布局。删除安装包旁的配置和翻译后，卸载仍使用英语并保留用户文件。
- 在中文 Windows 上验证 `language=auto` 自动显示中文。以 `fr-FR` 验证外部翻译可替换窗口标题和按钮，缺项使用内置中文。
- `target\distribution` 已更新 `InstallRs-0.1.0-windows-x86.exe`、`InstallRs-0.1.0-windows-x64.exe` 和各自的 SHA-256 文件，已核对架构、发布清单和哈希。Windows 10 x86 和 x64 实机验收仍待完成。

## 2026-12-17 · 模块 9 · 跟随系统浅色与深色

**已完成，待用户验收。**

- 安装向导启动时读取 Windows 应用颜色模式。自绘标题栏、页面、按钮、复选框和进度条与目录输入框采用同一主题，读取不到设置时使用浅色。Windows 文件夹选择器和原生提示框由系统绘制。[Windows 应用颜色设置](https://learn.microsoft.com/en-us/windows/apps/develop/settings/settings-common#personalization---colors)
- 运行中收到 Windows 设置消息或注册表变更通知时重绘界面，保留当前页面、路径、勾选状态及安装任务。[注册表变更通知](https://learn.microsoft.com/en-us/windows/win32/api/winreg/nf-winreg-regnotifychangekeyvalue)
- x86 和 x64 各通过 22 项 Rust 测试、格式检查和 Clippy。两份单 EXE 与 SHA-256 校验文件已更新至 `target\distribution`，已核对发布清单、架构与哈希。
- 在 Windows 11 x64 上验证两份发布包随当前系统深色启动，键盘可导航与关闭，向导可在 200% 和 125% 的显示器间移动。在隔离的主题设置下，两种架构均通过浅色启动、原窗口反复切换、目录文字保留、安装中切换后正常完成，以及完成页勾选保留。Windows 10 实机验收待完成。

## 2026-12-17 · 模块 10 · 安装与卸载布局

**已完成，待用户验收。**

- 安装首页分为上方介绍区和下方操作区。「开始安装」、目录输入框和浏览按钮在同一页。进度页用左右分栏展示状态和插画，进度条贴近底部。完成页将两项独立复选框放在完成按钮上方。[安装及卸载排版参考](https://ggniu.cn/articles/nsniuniuskin.html)
- 新版安装包写入的示例程序使用紧凑的卸载窗口。确认页显示目标路径，底部默认选中「取消」。开始卸载后按实际清理阶段显示进度，结果页在同一窗口显示。安装和卸载共用原有插画、自绘标题栏、中英文资源及浅深色配色。
- x86 和 x64 各通过 23 项 Rust 测试、格式检查和 Clippy。两份发布包及各自的 SHA-256 文件已更新至 `target\distribution`，架构、清单和哈希均已核对。
- 在 Windows 11 x64 上实测 x64 英文与 x86 中文安装卸载。核对了 125% 和 200% 跨屏布局、目录错误弹框、输入框回车安装、卸载确认页回车取消及完成页勾选。以占用示例程序的方式检查了卸载进度页，解除占用后卸载完成，用户文件保留，卸载登记和临时程序已清理。Windows 10 实机验收待完成。

## 2026-12-17 · 模块 10 · 渐变背景与进度轮播补充

**已完成，待用户验收。**

- 安装和卸载各页使用整窗连续渐变，按钮和复选框周围的背景与窗口对齐。
- 安装进度页通过 `install-rs.ini` 的 `progress_images` 和 `progress_interval_ms` 读取有序图片列表及切换间隔。默认间隔为 3000 毫秒，图片保留原比例。切换时同时淡出当前图和淡入下一张，离开进度页时停止轮播。无法读取的图片会跳过，没有有效图片时使用内置插画。[进度轮播配置](../README.md#安装进度图片轮播) · [GDI+ 图像透明度](https://learn.microsoft.com/en-us/windows/win32/gdiplus/-gdiplus-using-a-color-matrix-to-set-alpha-values-in-images-use)
- x86 和 x64 各通过 27 项 Rust 测试、格式检查和 Clippy。Windows 11 x64 实测两份发布包的安装、卸载、目录错误弹框和跨屏布局，校验了发布清单与 SHA-256。
- 在延长后台任务的验证构建中，分别以 650 和 1050 毫秒观察 PNG 和 JPEG 的实际过渡帧，确认能够循环、跳过坏图并在进入完成页后停止。浅色和深色窗口都通过了连续渐变检查。Windows 10 实机验收仍待完成。

## 2026-12-17 · 模块 11 · 命令行单文件打包

**已完成，待用户验收。**

- 新增 `install-rs-pack.exe`。用 `--resources`、`--config` 和 `--output` 指定资源目录、UTF-8 配置及输出文件，`--arch` 可选 `x86` 或 `x64`，默认 `x64`。生成的 EXE 内含应用文件、界面配置、可选翻译和轮播图片，发布时可单独分发。[打包命令](../README.md#用-cli-生成安装包) · [配置示例](../package.conf.example)
- 配置支持设置产品名、安装子目录和应用入口。应用文件可放在 `payload_dir` 指定的子目录，安装器单独使用资源目录中的翻译和图片。安装时记录本次写入的文件和目录及已选语言，卸载按记录清理并保留用户新增的文件。
- x86 和 x64 构建各通过 29 项 Rust 测试、格式检查和 Clippy。已校验两份安装器模板的架构、清单和 SHA-256，以及 `target\distribution\install-rs-pack.exe` 的 SHA-256。
- 在 Windows 11 x64 上，将 CLI 单独复制到临时目录，用包含中文、空格和 `&` 的路径生成两种架构的安装包。移走打包输入后，实测独立 EXE 的内嵌翻译和图片、安装文件哈希、空目录、应用启动、卸载登记及用户文件保留。安装产物未生成 INI 配置。Windows 10 x86 和 x64 实机验收仍待完成。
- 运行了 README 的打包命令，验证外置构建配置和已有输出保护。两份示例安装器也通过安装、目录错误弹框、125% 与 200% 跨屏切换、取消卸载及卸载清理回归验证。

## 2026-12-17 · 模块 11 · 产品信息配置补充

**已完成，待用户验收。**

- 新增 `app_guid`、`default_install_path`、`product_version` 和 `product_publisher`。产品信息统一使用配置示例中的小写字段名。[配置示例](../package.conf.example) · [字段说明](../README.md#用-cli-生成安装包)
- 默认路径可使用 Windows 环境变量，路径已包含产品子目录时直接使用该目录。省略应用入口时优先查找 `产品名.exe`，显式留空时打开安装目录。配置产品标识后，以该标识登记当前用户的卸载项，并记录版本和发布商。同名登记发生冲突时回滚本次安装，保留原有登记及文件。
- x86 和 x64 构建各通过 31 项 Rust 测试、格式检查和 Clippy。已在 Windows 11 x64 用小写配置项实测两种架构的打包安装，核对默认路径、应用入口和卸载登记。使用同一标识尝试跨架构重复安装时，本次安装被清理，原安装及登记得以保留。两种安装包均实测卸载和用户文件保留，Windows 10 实机验收待完成。
- 已更新 `target\distribution\install-rs-pack.exe` 和两份安装器模板，核对了架构和 SHA-256。

## 2026-12-17 · 模块 12 · 工作区与自动发布

**已完成本地实现与验证，待用户验收。**

- Cargo workspace 包含 `crates/installer`、`crates/bundle` 和 `crates/packer`。安装器的界面、向导和绘制归入 `ui`，目录选择、安装、启动和卸载归入 `installation`。根目录 `cargo run` 默认启动安装器，两份原生发布脚本继续输出到 `target\distribution`。
- npm workspace 提供 `install-rs-pack`。运行 `npm run pack:npm` 生成 `target\distribution\install-rs-pack-0.1.0.tgz`，归档内含 CLI、两种内嵌模板、许可和配置示例。[npm 使用及发布说明](../README.md#npm-打包与-github-自动发布)
- GitHub Actions 构建并验证 x86、x64 和 npm 归档。与 Cargo 和 npm 版本一致的稳定版本标签触发发布，通过 npm Trusted Publishing 上传同次验证后的归档。已验证工作流语法和标签版本检查，远端运行及 npm 发布待配置。[发布工作流](../.github/workflows/release.yml)
- x86 和 x64 各通过 31 项 Rust 测试、格式检查及 Clippy，已核对发布模板的架构、清单和 SHA-256。Windows 11 x64 上从 npm 归档离线安装 CLI，生成两种架构的独立 EXE 并验证安装、应用启动、重复安装回滚和卸载。Windows 10 实机验收待完成。

## 2026-12-17 · 模块 13 · 安装界面插画配置

**已完成，待用户验收。**

- 新增 `welcome_image`，从打包资源目录解析 PNG 或 JPEG 路径并随安装 EXE 分发。安装首页和完成页显示主插画，进度页优先显示有效的轮播图片。自定义插画缺失或无法解码时显示内置插画。[配置示例](../package.conf.example)
- Windows 11 x64 的 200% 缩放下验证了 x86 PNG 和 x64 JPEG 安装包。移走素材后检查了首页、完成页、进度页、轮播优先级及缺失和损坏图片的回退。示例安装器也通过了 EXE 同目录的相对图片路径验证。
- x86 和 x64 各通过 32 项 Rust 测试、格式检查及 Clippy。已更新并校验安装器模板、原生打包 CLI 和包含新配置示例的 npm 归档。Windows 10 实机验收待完成。

### 打包配置统一

- 安装器的产品信息、界面语言和图片统一由打包时的 `package.conf` 提供，生成的 EXE 直接读取内嵌配置。已移除 `install-rs.ini` 读取入口、示例和当前使用说明中的相关步骤。[打包配置](../package.conf.example)
- 已重新生成打包 CLI、x86 和 x64 模板及 npm 归档。两种架构各通过 32 项 Rust 测试及 Clippy。Windows 11 上验证了示例 EXE 的默认行为，以及通过 npm 打包器生成的两种架构的独立安装包可显示内嵌插画和界面语言，正常安装与卸载。

## 2026-12-17 · 模块 14 · 安装和卸载向导配色配置

**已完成，待用户验收。**

- 新增 `theme.light.*` 和 `theme.dark.*`。每套包含 23 个 `#RRGGBB` 配置项，覆盖背景渐变、主次按钮及状态、进度条、文本、输入框、复选框和标题栏按钮。已核对配置示例的全部 46 个颜色值与当前内置默认值一致。[配置示例](../package.conf.example)
- 安装向导从 EXE 读取配色并随 Windows 应用模式切换。已安装文件记录保存配色覆盖项，卸载向导依据该记录选色。旧记录以及缺省或无效的单项使用内置配色。[配置说明](../README.md#界面主题)
- x86 和 x64 各通过 33 项 Rust 测试、格式检查及 Clippy。在 Windows 11 x64 的系统深色模式、200% 缩放下移走打包输入，验证两种包的背景、主按钮、目录输入框、进度轨道与填充、完成页及卸载配色。实测缺省和无效值回退、首页控件边界和 Tab 导航。浅色和深色的单项解析分别通过测试。
- 已重新生成并校验 x86 与 x64 模板、原生打包 CLI 和 npm 归档。Windows 10 实机验收待完成。

## 2026-12-17 · 模块 15 · npm 函数式打包与 agent 技能

**已完成，待用户验收。**

- npm 包导出异步 `pack({ resources, config, output, arch })`，支持 ESM、CommonJS 和 TypeScript 类型。默认目标为 x64，函数成功返回生成 EXE 的绝对路径，原生错误会交给调用方处理。[Node.js API](../packages/install-rs-pack/README.md#nodejs-api)
- Agent 使用的 `SKILL.md` 随 npm 归档分发，包含资源路径、函数、命令行与产物检查的操作说明。发布工作流在已有的 CLI 烟测后，从实际安装的归档调用函数验证两种架构。[Agent skill](../packages/install-rs-pack/skills/install-rs-pack/SKILL.md)
- 在 Windows 11 使用 Node.js 24 离线安装重打的 npm 归档，验证了 ESM 生成默认 x64 包、CommonJS 生成 x86 包、含中文及 `&` 的路径、PE 架构和内嵌文件。无效参数会报错，重复输出会返回原生错误并保留原 EXE。原 CLI、类型文件及技能内容均在同一归档中验证通过。

### 打包配置参数说明

- 在 `package.conf.example` 中逐项补齐产品信息、安装路径、应用入口、界面语言、图片和配色的用途、格式及缺省规则，同一颜色项的浅色和深色值并列展示。npm README 和技能文档均指向随包提供的注释版示例。
- 已核对 54 个启用的示例值，重打并离线安装 npm 归档。核对了示例文件与仓库版本一致，并直接用归档内的示例生成了 x86 和 x64 独立 EXE。

## 2026-12-17 · 模块 16 · README 安装流程展示

**已完成，待用户验收。**

- README 首屏增加安装流程与常用入口，仓库结构移到开发说明旁。展示安装首页、实时进度和完成页，每张图可点击查看原图。[安装流程](../README.md#安装流程)
- 截图来自 Windows 11 x64、中文深色模式及 200% 缩放下实际运行的示例安装包。三张原图均为 1200 × 840 像素，进度图在写入文件至 51% 时截取，完成图展示两个默认未勾选的选项。本次示例安装和卸载均通过，测试文件和登记已清理。

### 安装与卸载截图布局

- README 调整为两行三列，上排显示安装首页、进度和完成，下排显示卸载确认、进度和完成。点击各图可查看原图。
- 三张卸载图为 Windows 11 中文深色模式下 x64 示例的实拍，200% 缩放，分辨率 1200 × 688。已核对卸载进度画面显示 50%，示例卸载正常完成，应用文件和登记被清理，测试添加的用户文件得到保留。

## 2026-12-18 · npm 公开发布包名调整

- npm 对原名称的相似性校验返回 E403。按注册表给出的 scope 改为 `@ylesxs/install-rs-pack`，工作区和锁文件已同步。文档、Node.js 导入示例和 Agent Skill 使用 scoped 包名。
- 发布工作流从 npm 清单计算归档名，构建验证与发布使用同一文件名和校验值。已验证工作流语法及当前版本的归档名 `ylesxs-install-rs-pack-0.1.0.tgz`。
- 已重打本地 npm 归档，离线安装后验证 CommonJS、ESM、x86 和 x64 独立 EXE、原生命令和 scoped npx 入口。首版待在 `@ylesxs` scope 下公开发布。[发布说明](../README.md#npm-打包与-github-自动发布)

## 2026-12-18 · 模块 17 · 安装包图标与卸载入口

**已完成本地实现与验证，待用户验收。**

- 打包 CLI 从解析后的 `app_exe` 复制多尺寸图标资源，在写入内嵌数据前更新安装 EXE。没有可用图标时使用原有默认图标。已验证 Electron 应用图标与生成的 x86、x64 安装包一致。
- 新生成的安装包将卸载程序放在安装目录，命名为 `<产品名>_Uinstall.exe`。双击和 Windows 卸载登记共用该入口。打包时会检查与该文件名冲突的应用资源。
- 在 Windows 11 x64（Build 26300、200% 缩放）移走打包输入后实测 x86 和 x64 安装。从安装包到卸载 EXE 的四种图标尺寸均与源 EXE 的图标资源一致。双击卸载可以清理安装文件和卸载登记，并保留用户添加的文件。
- 两种架构分别通过 35 项 Rust 测试及 Clippy。已离线安装本地 `@ylesxs/install-rs-pack@0.1.1` 归档，验证 Node.js API 可生成 x86、x64 EXE 以及由 `app-builder-bin` 生成的 gzip v2 `.blockmap` 和 SHA-512。本次归档待发布，Windows 10 实机验收待完成。
- 按要求将本次交付版本调整为 `0.1.2`，同步 Cargo 和 npm 清单及锁文件。已重建 x86、x64 模板及 npm 归档，从归档离线打包两种架构并核对生成的 EXE 产品版本。

### npm 发布归档路径修复

- 发布步骤用 `./distribution/` 指定本地归档，SHA-256 校验和发布命令读取同一个文件。
- 用 npm 11.21.3 的参数解析器复现旧路径被解析为 GitHub SSH 地址。已用 0.1.2 的实际归档离线验证修复后的路径，待 GitHub Actions 发布验证。

### 默认安装目录按产品命名

- 打包版在未指定默认路径时使用 `%LOCALAPPDATA%\{product_name}`，并在首页显示目标路径。配置 `install_folder` 时使用该目录名。所选路径已包含应用目录名时，安装只使用一层应用目录。
- 在 Windows 11 上验证 x86、x64 各 37 项 Rust 测试和 Clippy，覆盖默认路径、配置覆盖和实际文件写入。待用户验收。

## 2026-12-18 · 模块 18 · 资源压缩与固定卸载入口

**已完成本地实现与验证，待用户验收。**

- 新打包的应用安装后在安装目录生成 `Uinstall.exe`。双击和 Windows 卸载登记共用这个入口，打包时检查应用根目录中的同名冲突。旧安装记录仍按各自的卸载文件名读取。
- 打包器逐文件使用 DEFLATE 压缩资源，压缩后未缩小的文件按原始字节存放。安装和界面资源读取按需流式解压，校验解压长度及压缩流。封包读取保留对原有未压缩格式的支持。
- Windows 11 x64（Build 26300、200% 缩放）实测 x86、x64 单文件包，移走原资源后核对了内嵌安装界面资源、源文件与安装文件哈希、卸载登记及双击卸载。旧版未压缩封包也通过安装和卸载验证。
- 实际 Electron 应用资源为 382,009,816 字节，生成的 x64 安装包为 154,383,434 字节。已用 `app-builder-bin` 生成 `.blockmap` 并核对 EXE 的 SHA-512。
- x86、x64 各通过 41 项 Rust 测试、格式检查及 Clippy。本次改动待发布，Windows 10 实机验收待完成。

## 2026-12-18 · 模块 19 · 启动占位插画

**已完成本地实现与验证，待用户验收。**

- `package.conf` 的 `loading_image` 使用资源目录下的 PNG 或 JPEG。安装窗口先绘制占位图和准备提示，再在后台读取欢迎图与进度轮播图。准备完成后自动打开首页并显示安装和目录控件。
- 省略配置、图片缺失或解码失败时显示内置插画。中英文准备提示随界面语言切换。占位图保持比例并按当前 DPI 居中。
- Windows 11 x64、200% 缩放实测 x86 PNG、x64 JPEG，以及未配置、缺失、损坏三种回退。移走打包输入后捕捉到占位图帧和正式首页，核对了安装按钮的显示时序。
- x86 和 x64 各通过 42 项 Rust 测试与 Clippy。布局测试覆盖 100%、125%、150% 和 200% 缩放及加载期间的安装动作限制。改动待发布。

### 移除旧版卸载与封包兼容分支

- 移除按产品名拼接卸载文件名、旧安装记录版本和旧版封包页脚识别。当前应用包统一生成并登记 `Uinstall.exe`，同名冲突由负载保留路径校验拦截。
- x86 和 x64 各通过 40 项 Rust 测试、格式检查与 Clippy。在 Windows 11 x64、200% 缩放下用当前格式实测了两种架构的解包、`Uinstall.exe` 直接启动、登记清理与用户文件保留。改动待发布。

### 内置启动加载图

- 新增蓝紫加载环 `assets/loading.png`。安装器内嵌透明 PNG，在未配置 `loading_image` 或指定图片无法读取时显示。有效的自定义图片优先显示。
- Windows 11、200% 缩放下验证了 x86 PNG 与 x64 JPEG 覆盖、内置图的三种回退及欢迎页切换。三种回退与显式配置内置图的 1,326 个采样点完全一致。两种架构各通过 40 项 Rust 测试与 Clippy。

### 示例文件与目录使用英文名称

- 示例安装输出 `README.txt` 和 `resources\welcome.png`，同步安装清理测试及示例说明中的目录路径。中文说明源文件命名为 `readme.zh-CN.txt`。
- x86、x64 各通过 40 项 Rust 测试与 Clippy，包括示例文件写入和卸载清理。

## 2026-12-18 · 模块 20 · 安装包文件属性

**已完成本地实现与验证，待用户验收。**

- `app_name` 用于安装 EXE 文件属性。产品名称取该值，文件说明加 ` Setup`，原始文件名沿用模板的版本和 Windows 架构后缀。省略时使用模板原有的 InstallRs 属性，交付文件名由 `--output` 指定。
- 在 Windows 上读回 x86、x64 安装包，核对了带中文和空格的应用名、缺省属性、版本号、多尺寸应用图标和清单。两种架构各通过 43 项 Rust 测试、格式检查和 Clippy。改动待发布。

## 2026-12-18 · 模块 21 · 统一安装包入口

**已完成本地实现与验证，待用户验收。**

- 移除 `assets/sample` 及示例包的安装、快捷方式和卸载分支。直接运行裸模板会提示用 `install-rs-pack` 生成安装包。应用安装始终使用 CLI 内嵌的包，卸载依据安装记录清理。
- 新增 `scripts/verify-cli.ps1`，从 CLI 实际生成的 x86、x64 EXE 核对架构、文件属性、内嵌配置和负载原始字节。已用原生 CLI 和离线安装的 npm 归档验证。CI 的原生命令测试调用此脚本，Node.js API 测试继续运行。
- x86、x64 各通过 43 项 Rust 测试、格式检查和 Clippy。在 Windows 11 x64、200% 缩放下验证了两种裸模板的提示及退出状态。两种由 CLI 生成的单文件安装包在移走输入后完成安装和卸载，核对了负载哈希、卸载登记以及用户文件保留。


## 2026-12-21 · 0.1.3 发布

- 同步 Cargo 工作区和 npm 包版本到 0.1.3。本版包含资源压缩、启动占位图、`app_name` 文件属性、固定卸载入口 `Uinstall.exe` 和 CLI 统一安装入口。
- Windows 11 x64（Build 26300）上，x86 和 x64 各通过 43 项 Rust 测试、格式检查和 Clippy。重建了两种模板和 npm 归档。CLI 实测核对了两种安装包的架构、文件属性、配置和负载字节。
- 推送 `v0.1.3` 标签触发 GitHub Actions 验证并发布 npm 包。Windows 10 实机验收待完成。
- GitHub Actions 的 Windows 构建、npm 归档验证和发布均通过。npm 最新版本为 `@ylesxs/install-rs-pack@0.1.3`。[发布运行](https://github.com/ylesxs/install_rs/actions/runs/50711079919)
- `electron-template` 已锁定 0.1.3 并设置 `app_name`。在 Windows 11 x64 上用实际 x64 应用和 x86 测试负载验证了 EXE 文件属性、压缩负载、内嵌更新配置、v2 `.blockmap` 和 `latest.yml`。使用 `electron-updater` 从旧的 x64 安装包经 HTTP Range 重建了新版 EXE，SHA-512 一致。测试涵盖差分下载与重建，原地安装仍待支持。

## 2026-12-31 · 模块 22 · Ping 的 NSIS 迁移与原地升级

**已完成本地实现和隔离验证，待用户验收。** Cargo 和 npm 清单使用 0.1.4 候选版本。未发布 npm，未打标签。

- 新增显式配置 `upgrade=electron-nsis`。按固定 app_guid、产品名、安装位置、卸载命令、入口和 app.asar 识别旧包，支持 HKLM 两种视图和 HKCU。机器级安装延续原登记范围，需要时请求提权。默认模式继续拒绝同名冲突。
- 升级页显示只读原路径和升级按钮。应用文件先解包到同卷暂存目录，提交时逐个备份替换文件。更新原卸载项到 `Uinstall.exe`，保留安装身份和已识别的快捷方式选择。旧 NSIS 没有清单，首次只替换新负载同路径文件和匹配的卸载 EXE，保留其他文件。后续按收据清理过期文件。全新安装完成时添加当前用户开始菜单入口。
- Windows 11 x64 Build 26300，192 DPI（200%）。VS 开发人员 PowerShell 下 `cargo fmt --all -- --check`、工作区测试和 Clippy 均通过，x64 和 i686 各 49 项常规测试。布局覆盖 100%、125%、150%、200%。另用 `INSTALL_RS_CHECK_SETUP` 指向最终 Ping Dev 安装包，两种架构分别运行 `detect_existing_installation_read_only`，均成功识别本机 Machine64 的 Ping Chat Dev 1.23.0.0 和 `uninst.exe`，未写入该安装。
- 通过 `scripts/package-windows.ps1`、`scripts/package-cli.ps1` 构建模板和 CLI，`scripts/verify-cli.ps1` 通过。CLI SHA-256 为 `eb7960fe0430fdda4d46f99ee84b12b4e435b161a71a19c8977f1e383f1e1326`。Ping 在 `codex/install-rs-upgrade` 分支随仓库分发 CLI、校验文件和许可。
- `scripts/verify-upgrade.ps1` 用随机 HKCU 登记和临时目录实测 x86 electron-builder 卸载命令和 x64 自定义 NSIS 命令。x64 输入使用原 Ping Dev 08ac3 与新 ea57d 应用目录，旧 app.asar 与本机安装哈希一致。锁住 app.asar 后核对登记及文件回滚，同窗口重试，再执行一次覆盖升级。两次核对 182 个应用文件的 SHA-256，卸载后仅保留额外的 user.txt。x86 测试负载另通过全新安装、开始菜单和卸载检查。测试中验证了回车操作，后台模拟按键曾失焦，最终脚本改用按钮通知后全流程独立通过。
- 待验收机器级 UAC 允许及取消、Program Files 写入与多用户快捷方式、Windows 10 实机、Windows ARM64 客户端、真实账号数据和应用启动。未对用户现装客户端执行替换或卸载。

## 2026-12-31 · 模块 22 · 自动升级与关闭运行中的客户端

**已完成本地实现和隔离验证，待用户验收。**

- 识别到唯一匹配的旧 NSIS 或 InstallRs 安装后，加载完成直接进入进度页。首次安装仍显示目录选择，机器级操作保留系统提权。失败或取消后点击「重试」直接重启更新任务。成功后保留完成页和原有快捷方式及自启动选项。
- 同卷暂存后再次校验登记，按可执行文件完整路径匹配进程，向其顶层窗口发送 `WM_CLOSE`，含托盘隐藏的 Electron 窗口。最多等待 12 秒，不强制结束。拒绝退出、超时或共享占用时清理本次变更，弹窗指明应用并提示手动退出。退出后复查登记再提交。同步更新中英文资源。
- Windows 11 x64 Build 26300、192 DPI（200%），VS 开发人员 PowerShell 下格式检查、测试和 Clippy 通过。x64、i686 各 50 项常规测试，另分别用最终 Ping 包跑只读检测，均识别到当前用户的 InstallRs 安装。布局测试覆盖 100%、125%、150%、200%。两种模板通过 `scripts/package-windows.ps1` 构建，串行重跑 `scripts/package-cli.ps1` 和 `scripts/verify-cli.ps1` 通过。
- `scripts/verify-upgrade.ps1` 使用临时目录及随机 HKCU 登记。x86 托盘程序拒绝首次关闭，验证弹窗包含产品名和手动退出说明，关闭后重试能自动退出新的实例。不同目录的同名进程继续运行。二次升级、全新安装、开始菜单及卸载通过。x64 用 Ping Dev 08ac3、ea57d 的应用目录副本验证文件占用弹窗、回滚、重试、再次自动更新和卸载。两轮核对全部 182 个文件的 SHA-256，额外的用户文件保留。
- 另用 Ping 依赖中的 Electron 44.4.3 构建隔离空白应用，隐藏的 BrowserWindow 收到关闭事件，触发 `will-quit`，主进程、渲染和工具进程正常退出。中文向导未显示升级确认，文件和登记已更新，按 Enter 完成。
- Ping 的 `codex/install-rs-upgrade` 分支已同步打包器及校验文件。CLI SHA-256 为 `29a04fea69015259fa8827aaedc042ab05e72b6042f3009e300cb42467b56ccf`。复用现有 Dev x64 应用目录重新封装，配置与初次构建相同。未关闭或替换本机客户端，仍待真实登录及会议场景、管理员授权与系统级写入、Windows 10 和 ARM64 验收。未发布 npm。

## 2026-12-31 · 模块 22 · Ping 启用 Zstandard 与 SQLite 架构筛选

**已完成本地构建和隔离测试，待用户验收。**

- 在 `package.conf` 支持 `compression=zstd`，以 10 级逐文件压缩，写入帧校验和，解压时限制窗口大小，验证帧边界和原始长度。压缩后不变小的文件按原样存放。新格式使用 `InstallRsBundle3`，未指定压缩方式的项目沿用 zlib 和 `InstallRsBundle2`。安装收据格式不变。
- Windows 发布脚本将静态 CRT 配置应用到原生库，安装器、CLI 和 npm 本地归档随附 Zstandard 与 Rust 绑定的许可。Ping 分支 `codex/install-rs-upgrade` 已同步 CLI 和 SHA-256 校验文件。CLI 的 SHA-256 为 `9e4c96d47475f72a569ba252b9256d3d58595dc96ef24660765b118d46764c02`。
- Windows 11 x64 Build 26300，192 DPI（200%）。VS 开发人员 PowerShell 下 x64、i686 各 53 项常规测试和格式、Clippy 检查通过。两种模板和 CLI 均完成发布构建，`dumpbin /DEPENDENTS` 未发现额外的 Zstd 或 VC 运行时 DLL。原生 CLI 及离线安装的本地 npm 归档均通过 `scripts/verify-cli.ps1` 的两种架构默认格式及 Zstd 帧验证。
- Ping 在 Windows 生成 ASAR 前按应用架构筛选 SQLite 预编译文件。实际 x64 Dev 包保留 `win32-x64.node`，移除其他 7 个预编译文件。用 Electron 44.4.3 验证了打包后 SQLite 模块的内存数据库读写。完整重建的 `PingDev-1.23.0-dd932-setup.exe` 为 181,316,394 字节（172.92 MiB），比上一版 205.66 MiB 减少 32.74 MiB（15.92%）。逐个解压核对 175 个文件的 SHA-256，165 个使用 Zstd，10 个原样存储。
- 两种架构用新 Dev 包做只读检测，均识别到本机 HKCU 旧安装，未实际关闭或升级该客户端。在随机 HKCU 登记和临时目录中从旧 NSIS 负载直接升级到 Zstd 包，验证了拒绝退出提示、同名进程隔离、占用回滚、重试、再次升级、卸载及用户文件保留。x86 另验证了全新安装和开始菜单。
- 使用 `-PreviousCli` 和 ea57d 的旧目录副本另跑一次两种架构的升级。旧版 zlib 安装升级到 Zstd 后保留安装 ID，x64 旧清单里多出的 7 个 SQLite 文件全部清理，新文件哈希和卸载结果通过。
- 待验收机器级 UAC、Windows 10、ARM64 实机及真实登录场景。未签名或发布。

## 2026-12-31 · 模块 22 · 升级前确认和修改安装目录

**已完成本地构建和隔离验证，待用户验收。**

- 按本轮要求，识别到旧 NSIS 或 InstallRs 后显示「确认更新目录」。输入框预填原路径，支持编辑和浏览，显示的是最终安装目录。允许原地更新或选择互不包含的本地新目录、空目录。目录错误弹窗关闭后可继续修改。点击「开始更新」才暂存文件并请求原应用正常退出，退出失败仍提示手动关闭，重试保留已确认的路径。中英文资源已同步。
- 改目录时在原盘备份可确认归属的文件，在目标盘暂存新文件。保留安装身份和范围，更新卸载登记、旧版位置、可识别的开始菜单、桌面和自启动项。出错时尝试回滚文件、快捷方式与注册表。原目录的用户文件留在原处。旧 NSIS 缺少逐文件记录，首次迁移只接管新包同路径文件和识别出的旧卸载程序。
- Windows 11 x64 Build 26300，192 DPI（200%）。使用 VS 开发人员 PowerShell，x64、i686 各通过 54 项常规测试，格式检查和 Clippy 通过。覆盖升级等待确认、无效路径、提交登记失败时回滚和 100%、125%、150%、200% 布局。两种模板和 CLI 已构建，原生 CLI 与本地离线安装的 npm 归档通过 `scripts/verify-cli.ps1` 双架构 zlib 和 Zstd 验证。
- `scripts/verify-upgrade.ps1 -MoveDirectory` 使用随机 HKCU 登记和临时目录。x86 验证托盘拒绝退出、同名进程隔离、手动关闭提示、重试、全新安装再迁移和开始菜单。x64 使用 Ping Dev 08ac3 和 360a3 应用目录副本。两种架构都验证了拒绝非空目录、改到空目录、从 D 盘迁至 C 盘、用户文件保留和卸载。锁定 app.asar 时回滚成功。加 `-PreviousCli` 另验证从 ea57d 的 zlib 版本跨盘升级到 Zstd，安装 ID 保持不变。
- 隔离 Electron 44.4.3 空白应用验证中文向导。回车打开目录选择器，取消后保留原路径和进程。回车确认后隐藏窗口接收关闭请求，触发 `will-quit` 并正常退出，原地更新后可用回车完成。
- Ping 的 `codex/install-rs-upgrade` 分支已同步 CLI 和校验文件，CLI SHA-256 为 `676c0eda29b1b107b5f16c442188de6157f3953fb5995b06fef0183a434c703a`。复用 Dev 360a3 的应用目录，在 `artifacts/confirmed-directory-360a3/` 单独生成 172.95 MiB 安装包。插件三项测试通过，实际包内 175 个文件逐一解压核对 SHA-256。通过 `INSTALL_RS_CHECK_SETUP` 分别运行两种架构的只读检测，均识别到本机 HKCU 安装，未退出或替换现装客户端。
- 待验收真实登录及会议场景、机器级安装与 UAC、多用户快捷方式、Windows 10 和 ARM64 实机。未签名或发布。

## 2026-12-31 · 模块 22 · 更换目录和更新页布局

**已完成本地构建和隔离验证，待用户验收。**

- 更新页去掉标题下的说明文字，将可编辑路径和「更换目录」放在同一行，「开始更新」置于窗口底部居中，底边留 32 个逻辑像素。首次安装保留原有「浏览」和布局。同步修改简体中文、英语资源。
- 用系统选择器更换到盘符或非空父目录时，先在输入框中补上应用目录，选中空目录、原目录或已匹配名称的目录时保留选择。可继续修改，手动输入的完整路径不追加目录。仍校验最终位置，避免覆盖已有文件或与旧目录互相包含。
- Windows 11 x64 Build 26300，192 DPI（200%）。VS 开发人员 PowerShell 下 x64、i686 各通过 55 项常规测试，格式检查和 Clippy 均通过。布局测试覆盖 100%、125%、150%、200%。两种模板与 CLI 完成发布构建，原生 CLI 及本地 npm 归档通过 `scripts/verify-cli.ps1` 双架构默认格式和 Zstd 验证。
- `scripts/verify-upgrade.ps1` 在随机 HKCU 身份下验证两种架构的原地更新、关闭失败提示、重试、第二次更新及卸载。加 `-MoveDirectory` 验证空目录、跨盘迁移、登记、快捷方式和用户文件保留，x64 使用 Ping Dev 08ac3 与 360a3 的目录副本。脚本新增实际控件位置检查，另用系统选择器验证非空父目录回填和更新。
- 隔离 Electron 44.4.3 中文向导实测回车打开「更换目录」，取消时保留路径和运行中的程序。第一次自动检查在系统弹窗刚关闭时读到了旧输入，改为等待路径回填后通过。确认前未创建应用子目录或关闭程序。回车确认后应用正常触发 `will-quit`，安装文件和登记均指向新目录，所选父目录中的其他文件保留。已查看 200% 缩放下的实际窗口截图。
- Ping 的 `codex/install-rs-upgrade` 分支更新了打包器和校验文件，CLI SHA-256 为 `708f450e8396fcc1c649e931fec2dfb95210f39c07371063adaa1b534a04c570`。复用上一轮 360a3 的 Dev 应用目录，生成 `artifacts/change-directory-360a3/PingDev-1.23.0-360a3-setup.exe`（172.95 MiB）。插件三项测试和 175 个文件的逐项哈希核对通过。两种架构均只读识别到本机现装客户端，未执行替换。
- 仍待验收机器级 UAC、Windows 10、ARM64 和真实登录及会议场景。未签名或发布。

## 2026-12-31 · 模块 22 · 安装或更新后点击完成启动应用

**已完成本地构建和隔离验证，待用户验收。**

- 打包配置新增 `launch_on_finish`，默认 `false`。启用时检查包内存在 `app_exe` 指定或按产品名找到的 EXE。该开关只控制本次安装或更新，独立于开机自启动选项，卸载不使用。
- 点击「完成」后先应用快捷方式和自启动选项。保存失败时允许调整后重试，保存成功后按配置从最终安装位置启动应用一次。入口 EXE 所在目录为工作目录。安装器以管理员权限运行时，交由桌面外壳启动。若入口缺失或启动失败，提示手动打开应用，保留已完成的安装。中英文资源和配置示例已同步。
- Windows 11 x64 Build 26300，192 DPI（200%）。VS 开发人员 PowerShell 下格式检查和 Clippy 通过，x64、i686 各 56 项常规测试通过。使用 `scripts/package-windows.ps1`、`scripts/package-cli.ps1` 构建两种模板及 CLI，原生 CLI 和离线安装的本地 npm 归档均通过 `scripts/verify-cli.ps1`。
- 使用 `scripts/verify-upgrade.ps1` 的默认配置、`-LaunchOnFinish` 和 `-MoveDirectory -LaunchOnFinish` 三组测试。随机 HKCU 登记和临时测试程序验证了两种架构的首次安装、从 NSIS 原地更新、二次更新、跨盘迁移、关闭失败重试及卸载。开启时只在点击「完成」后启动一次，路径与工作目录正确，关闭时没有启动。
- 临时安装包另验证了直接关闭完成页、回车完成、连续点击、含中文与空格的嵌套入口、缺失入口时英文提示和安装保留。单独以普通用户调用桌面外壳启动函数，临时应用的启动路径与工作目录正确。另用 Electron 44.4.3 隔离空白应用验证中文向导，旧版隐藏窗口正常退出，更新后按回车确认「完成」，新版应用仅一次进入就绪状态。
- Ping 分支 `codex/install-rs-upgrade` 的 Windows 插件已开启 `launch_on_finish=true`，CLI SHA-256 为 `f5ce3fc988b0cc7b23aa0a63f2f8bf7a034ca975af1d1e7174f8818dc30ad7e8`。插件三项测试通过。使用 Dev 840f6 的应用副本独立生成 `artifacts/launch-on-finish-840f6/PingDev-1.23.0-840f6-setup.exe`（172.97 MiB）。从实际包内核对了启动参数、入口和 175 个文件哈希。两种架构均只读识别本机现装客户端，未启动或替换该客户端。
- 待验收机器级 UAC 及提权后的实际账号、Windows 10、ARM64 和 Ping 登录场景。未签名或发布。

## 2026-12-31 · 模块 22 · 更新页图标下方显示应用名称

**已完成本地构建和界面验证，待用户验收。**

- 更新页图标下方改用安装包的 `product_name`，与 Windows 卸载列表一致。移除中英文固定标题，保留首次安装、进度、完成和卸载页文案。补充两种语言的产品名和四档 DPI 布局测试。
- Windows 11 x64 Build 26300，192 DPI（200%）。VS 开发人员 PowerShell 下格式检查和 Clippy 通过，x64、i686 各通过 57 项常规测试。两种模板和 CLI 已重新构建，原生打包器和离线 npm 归档均通过 `scripts/verify-cli.ps1`。
- 用随机 HKCU 登记在隔离目录实测。中文 x64 显示「Ping Chat Dev」，英文 x86 测试包显示「Ping Chat UAT」。已核对窗口截图、回车打开选择器和取消后保留原目录。运行 `scripts/verify-upgrade.ps1 -MoveDirectory -LaunchOnFinish`，两种架构的更新、迁移、完成后启动和卸载通过。
- Ping 的 `codex/install-rs-upgrade` 工作区同步了 CLI 和校验文件，CLI SHA-256 为 `6de13e580cf8678619e913cb8878b3b1e01be3107e9472275af71de6f15beb90`。复用 d84f8 应用副本，单独生成 `artifacts/app-name-d84f8/PingDev-1.23.0-d84f8-setup.exe`。插件三项测试通过，包内产品名、启动选项、Zstd 配置和 175 个文件哈希已核对。未改动现装客户端，未签名或发布。

## 2026-12-31 · 模块 22 · 点击完成先关闭向导再启动应用

**已完成本地构建和隔离验证，待用户验收。**

- 开启 `launch_on_finish` 时，点击「完成」立即隐藏向导。保存快捷方式和开机自启动选项失败时恢复完成页，可重试。成功后关闭向导，窗口销毁且消息循环退出后才请求 Windows 启动应用。启动失败时用独立弹窗提示手动打开，保留已安装的文件和登记。
- Windows 11 x64 Build 26300，192 DPI（200%）。使用 VS 开发人员 PowerShell 运行格式检查和 Clippy，x64、i686 各通过 57 项常规测试。x64 首次运行时一项更新测试在移动文件时遇到访问被拒绝，单项重跑和之后四次工作区测试均通过。两种模板与 CLI 已重建，原生 CLI 和本地离线 npm 归档均通过 `scripts/verify-cli.ps1`。
- `scripts/verify-upgrade.ps1` 增加了测试应用入口检查，按随机产品名确认原向导窗口已销毁。默认配置、`-LaunchOnFinish` 及 `-MoveDirectory -LaunchOnFinish` 三组测试通过，覆盖两种架构的首次安装、NSIS 原地更新、二次更新、跨盘迁移、关闭失败重试和卸载。另用临时安装包验证直接关闭、回车完成、连续点击、保存失败后重试和入口缺失时独立提示。
- 隔离的 Electron 44.4.3 空白应用原地更新测试中，按回车完成后约 15 毫秒观察到向导隐藏，约 30 毫秒确认窗口销毁，约 2.4 秒后应用进入启动代码。应用只启动一次，工作目录正确。
- Ping 的 `codex/install-rs-upgrade` 工作区同步了 CLI 和校验文件，CLI SHA-256 为 `0d6947ff053b8d7069c9673723dc7ac1847bd54d6aee31c96aac667b4f3bb9ad`。复用 d84f8 应用副本生成 `artifacts/close-before-launch-d84f8/PingDev-1.23.0-d84f8-setup.exe`（172.97 MiB）。插件三项测试和 175 个文件的哈希核对通过。两种架构均只读识别本机现装客户端，未启动或替换。机器级 UAC、Windows 10、ARM64 和真实账号场景待验收。未签名或发布。

## 2026-12-31 · 模块 22 · 统一安装与更新的应用名称和按钮布局

**已完成本地构建、界面和隔离验证，待用户验收。**

- 安装和更新的目录页、完成页统一在图标下方只显示 `product_name`。首次安装复用更新页的目录栏和底部居中主按钮布局。完成页保留两个复选框和「完成」按钮，保存选项或启动失败的弹窗保留原来的标题。同步清理中英文无用文案，更新 README 的实拍截图和配置说明。
- Windows 11 x64 Build 26300，192 DPI（200%）。VS 开发人员 PowerShell 下格式检查和 Clippy 通过，x64、i686 各通过 58 项常规测试，覆盖 100%、125%、150% 和 200% 缩放，两种模板和打包器已重建。原生 CLI 和离线 npm 归档均通过 `scripts/verify-cli.ps1`。
- 使用临时目录和随机 HKCU 登记运行 `scripts/verify-upgrade.ps1 -MoveDirectory -LaunchOnFinish`，核对两种架构的底部按钮、目录迁移、重试、完成后启动和卸载。另用中文 x64、英文 x86 测试包检查实际截图、回车浏览和取消、切换两个复选框及按安装时保存的语言卸载。同一产品的安装完成页与更新完成页截图一致。模拟登记冲突后点击「返回」，页面与开始前的截图一致，重试安装和卸载成功。
- Ping 的 `codex/install-rs-upgrade` 工作区已同步打包器及校验文件，CLI SHA-256 为 `d50d4081c0cb489dca25193d55ad1702ec8f27c626253a5f082be6d03ca5a410`。使用 d84f8 应用副本生成 `artifacts/product-layout-d84f8/PingDev-1.23.0-d84f8-setup.exe`（172.96 MiB）。插件三项测试及包内 175 个文件的哈希核对通过。两种架构均只读识别本机现装客户端，未启动或替换。Windows 10、ARM64、机器级 UAC 和真实账号场景待验收。未签名或发布。

## 2026-12-31 · 模块 22 · 简化卸载确认并平滑切换页面

**已完成本地构建和隔离验证，待用户验收。**

- 卸载确认页右侧只留「是否卸载此应用？」，删除清理说明和路径，保留「取消」的默认焦点。确认、进度和成功页的标题与插图对齐。同步清理中英文旧翻译和展示用路径，更新 README 截图。卸载仍按安装收据核对实际目录和文件。
- 安装、更新和卸载共用 160 毫秒淡出和淡入。切页前在内存中绘制目标页，中途任务完成时接续当前画面。控件在完整画面就绪后恢复，目录错误提示随后弹出。修复了快速卸载时标题重叠、目录提示早于输入框显示、按钮恢复时短暂闪白的问题。系统关闭动画或无法创建缓冲时直接切换，尺寸、DPI 和主题变化时结束过渡。
- Windows 11 x64 Build 26300，192 DPI（200%）。VS 开发人员 PowerShell 下格式检查及 Clippy 通过，x64、i686 各通过 59 项常规测试，覆盖 100%、125%、150% 和 200% 的布局。重建两种模板及打包器，原生 CLI 和本地离线 npm 归档均通过 `scripts/verify-cli.ps1`。两种架构的 `scripts/verify-upgrade.ps1 -MoveDirectory -LaunchOnFinish` 通过，覆盖旧 NSIS 登记、跨盘更新、关闭失败和目录重试、回滚、完成后启动及卸载保留用户文件。
- 中英文临时安装包验证了回车选择目录、取消浏览、两个完成选项、更新和按保存语言卸载。一次英文 x86 的退出检查失败，当时已显示完成页，复查文件和登记均已清理。分开记录退出码、路径和登记后连续两轮通过，最终 x64、x86 退出码均为 0。最终卸载回放的 20 帧未见插图位移、黑帧或按钮闪白。英文安装向导刚出现时 `PrintWindow` 有一次在首次绘制前采到黑图，7 次独立启动直接采样窗口背景均未复现，待实机核对冷启动。
- 本机无匹配 Ping Dev 的卸载登记，直接针对 Dev 包的只读检查未找到旧安装。两种架构改用随机登记的临时安装后，只读识别均通过。未启动或替换本机客户端。Ping 分支已同步打包器，CLI SHA-256 为 `29c2f9af3189aa859a4658c6862230fb605a0533631ab00ad2fb86cce1ceae85`。从 Dev 0d9d2 副本生成 `artifacts/page-transition-0d9d2/PingDev-1.23.0-0d9d2-setup.exe`（172.98 MiB），插件三项测试及包内 175 个文件的哈希核对通过。Windows 10、ARM64、机器级 UAC 和真实账号场景待验收。未签名或发布。

## 2026-12-31 · 模块 22 · 精简卸载进度页

**已完成本地构建和隔离验证，待用户验收。**

- 卸载进度页右侧只显示「正在卸载」或「Uninstalling」，移除说明文字、对应的语言键和打包时的别名。保留底部进度、结果页清理警告和失败原因。更新 README 实拍图和四种 DPI 下的布局测试。
- Windows 11 x64 Build 26300，192 DPI（200%）。VS 开发人员 PowerShell 下格式检查、Clippy 通过，x64 和 i686 各通过 59 项常规测试。原生 CLI 和离线 npm 归档均通过 `scripts/verify-cli.ps1`。中文 x64 和英文 x86 临时安装包分别采集 20 帧及 18 帧，确认进度页无副说明，插图稳定，50% 进度条和百分比可见。卸载退出码为 0，测试目录和登记均已清理。
- 英文更新完成页首次验证时「创建快捷方式」的键盘操作检查超时。恢复测试脚本提前清理的临时登记后用对应卸载器清理，另用全新随机登记复测，安装、识别、更新、两个复选框的键盘操作和卸载均通过。
- Ping 的 `codex/install-rs-upgrade` 工作区已同步打包器及校验文件，CLI SHA-256 为 `68a1080bca373844ae0ba2f43fd48754c40a41d322ff0771d1d3f14c1c5661cd`。复用 Dev 0d9d2 应用副本生成 `artifacts/uninstall-title-0d9d2/PingDev-1.23.0-0d9d2-setup.exe`（172.98 MiB）。插件三项测试和 175 个文件的哈希核对通过。未改动现装客户端，未签名或发布。Windows 10 和真实客户端体验待验收。

## 2026-12-31 · 模块 22 · 修复卸载完成后误报目录占用

**已复现并修复，完成隔离验证，待用户验收。**

- 用旧版 CLI 创建临时应用，从其安装目录启动 `Uinstall.exe`。卸载助手继承了安装目录，删除文件、收据和登记后移除空目录失败，界面报 Windows 错误 32。改为由临时目录启动助手及后续清理进程。最终移除根目录时若遇共享冲突，每 50 毫秒重试一次，约 250 毫秒后仍占用则保留目录，进度到达 100%。程序文件、收据或卸载登记清理失败仍会报错。
- Windows 11 x64 Build 26300，192 DPI（200%）。VS 开发人员 PowerShell 中格式检查和 Clippy 通过，x64、i686 各通过 60 项常规测试。新增的 Windows 测试锁定应用文件并核对失败后可重试，再锁定安装根目录核对成功及文件清理。原生 CLI 与离线 npm 归档均通过 `scripts/verify-cli.ps1`。
- x86、x64 临时安装包均从安装目录启动卸载，正常情况下移除整个空目录。外部句柄在重试期间释放时成功移除目录，持续占用时保留空目录。额外用户文件保持原样。四类场景均显示「卸载完成」且清除登记。更新 `scripts/verify-upgrade.ps1` 检查工作目录和空目录清理，使用 `-MoveDirectory -LaunchOnFinish` 验证两种架构的 NSIS 迁移、占用回滚、重试、跨盘更新和完成后启动。
- Ping 分支已同步打包器和校验文件，CLI SHA-256 为 `5eba7e232f1758bb022293bafc2cabd6ec1a38fbee203128f55ed0a773cf110c`。使用 Dev 1.24.0 46f17 应用副本生成 `artifacts/uninstall-directory-46f17/PingDev-1.24.0-46f17-setup.exe`（172.98 MiB）。三项插件测试和 175 个文件的哈希核对通过，打包后的安装器代码与新模板一致。未改动本机现装客户端或原 `dist`，未签名或发布。Windows 10、机器级 UAC、ARM64 和实际客户端待验收。

## 2026-12-31 · 模块 10 补充 · 按界面语言选择进度轮播图

**已完成本地构建和隔离验证，待用户验收。**

- `package.conf` 新增 `progress_images.<语言标签>`。安装和更新按选中的语言、父标签、对应的内置翻译语言和原有 `progress_images` 顺序查找。标签忽略大小写并兼容下划线。只使用第一组有有效图片的列表，跳过缺图与解码失败的图片。一张图时静态显示，全部不可用时回退到主插画。保留语言选择、卸载翻译快照与切换间隔。同步更新示例配置、README 和 npm 文档。
- Windows 11 x64 Build 26300，192 DPI（200%），系统显示语言为 zh-CN。VS 开发人员 PowerShell 下格式检查、Clippy 通过，x64 和 i686 各通过 64 项常规测试。原生 CLI 和离线 npm 归档均通过 `scripts/verify-cli.ps1`，核对了 npm 包中的配置示例与仓库一致。
- 用 CLI 创建临时安装包并逐帧检查。中文 x64 安装、更新与自动语言依次播放箱子和圆环，英文 en-US x86 以相反顺序播放。en-GB 的资源缺失或损坏时使用英语通用组的单张图。自定义法语 fr-CA 的图片无效时使用通用组，旧配置仍正常展示。使用 `payload_dir=app` 后插画和翻译均未写入应用目录。各包按保存语言卸载，文件、登记及开始菜单入口均已清理。首次自动语言测试的卸载结束检查未通过，复查无残留，独立记录退出码后重测为 0。
- 已同步 Ping 分支的打包器及校验文件，CLI SHA-256 为 `c9123ed93d2dc3435b0064227b9df84c2126aa1bc6e9a5a2983c26b82deb803e`，插件三项测试通过。Ping 的现有图片配置保持不变。未发布 npm 或客户端版本。Windows 10 和实际品牌素材待验收。

## 2026-12-31 · 模块 10 补充 · 安装和更新整窗幻灯片

**已完成本地构建和隔离验证，待用户验收。**

- `progress_images` 和按语言选择的列表共用整窗绘制。图片按原比例居中裁切，单张静态显示，多张交叉淡化。最多缓存两张窗口大小的画面，切换时单独绘制底部的进度条与百分比。轮播期间隐藏标题、说明和标题栏按钮，保留顶部拖动及 Alt+F4 取消确认。退出进度页后释放画面缓存并恢复按钮。无可用图时沿用普通进度页。卸载流程保持原有布局。
- Windows 11 x64 Build 26300，192 DPI（200%），系统显示语言 zh-CN。VS 开发人员 PowerShell 下格式检查、Clippy 和锁定依赖的工作区测试通过。x64 和 i686 各通过 66 项常规测试，并针对临时安装分别通过只读识别用例。新增 100%、125%、150%、200% 的居中裁切测试和浅色、深色离屏绘制测试，检查静止和过渡画面的正文区、百分比和进度条。原生、Ping 随附和离线 npm 归档的 CLI 都通过 `scripts/verify-cli.ps1`。npm 包中的配置示例与仓库一致。
- 用 CLI 生成临时安装包，在安装及更新中逐帧核对横图、竖图、PNG、JPEG、单张、语言回退、通用列表及坏图回退。用 Ping 的 4 张中英文素材核对实际画面，截图见 `target/full-slides-3c5e6774`。验证顶部拖动区域、回车、Alt+F4 继续与取消、清理后重试，按安装时保存的语言卸载。一次英文复测误等更新按钮，随后模拟回车遇到一次卸载进程退出超时，复查无残留，独立复测退出码为 0。另一次模拟回车未离开安装首页。按仓库验收脚本直接发送按钮通知后，四组测试均退出 0，目录和登记清理完成。
- `scripts/verify-upgrade.ps1 -MoveDirectory -LaunchOnFinish` 验证了两种架构的 HKCU 旧 NSIS 登记迁移、拒绝退出、占用回滚、跨盘更新、完成后启动、保留用户文件与卸载。Ping 分支同步了 CLI 和校验文件，SHA-256 为 `ccbd4204b5f5c3887351fd6582b578efc7cb5a196e780a981f44706a747fa15a`，插件三项测试通过。另用 1.24.0 Dev 的现有应用目录副本生成预览包，核对了 175 个应用文件和 5 个仅供安装器使用的图片。没有运行现装 Ping 或发布版本。
- Ping 素材为 570 × 345，200% 显示时图中文字略模糊，边缘装饰有裁切。建议提供 1200 × 840 的无外边框原图。Windows 10、ARM64、机器级 UAC 和实机 Ping 升级待验收。

## 2026-12-31 · 模块 10 补充 · 轮播期间的窗口按钮与 Ping 安装素材

**已完成本地构建和隔离验证，待用户验收。**

- 安装和更新的整窗轮播保留右上角的最小化和关闭按钮。按钮从整窗图片或页面过渡帧中读取自身区域的背景，随当前帧刷新。图片上使用半透明底色和白色图标，悬停沿用主题配色。标题栏其他区域仍可拖动。底部进度条和百分比保持独立绘制。更新了配置示例和中英文说明。
- Windows 11 x64 Build 26300，192 DPI（200%）。VS 开发人员 PowerShell 下格式、Clippy、x64 与 i686 锁定依赖的工作区测试通过，每种架构 66 项常规测试，并用临时安装通过只读识别用例。离屏测试增加了按钮圆角处的图像衔接和图标绘制检查。原生、随 Ping 分发和离线 npm 归档的打包器均通过 `scripts/verify-cli.ps1`。
- CLI 临时包实测中文安装与更新、英文安装、单张图片、坏图回退、最小化与恢复、标题栏拖动区域及关闭按钮。关闭确认先选继续，再选取消，清理后可返回重试。四组测试按保存语言卸载，退出码均为 0，目录和登记清理完成。截图见 `target/caption-slides-15ef4bb9`。`scripts/verify-upgrade.ps1 -MoveDirectory -LaunchOnFinish` 通过两种架构的 HKCU 旧 NSIS 升级、拒绝退出与占用回滚、换目录、完成启动、保留用户文件和卸载。
- Ping 的 Windows 插件从当前品牌的 `install` 目录封装主插画和中英文进度图。通过 `payload_dir=app` 分离实际应用与五张安装器图片。CLI SHA-256 为 `d3f5328961fbbd68f16fa0dc19743b936da7b7c01361827a84965ba872253cf7`。插件五项测试、格式检查、缺少图片时的临时目录清理及实际 Dev 包的 175 个应用文件和 5 张图片哈希核对通过。安装包与截图位于 Ping 的 `artifacts/installer-caption-5d2bf`。未重编 Electron 或覆盖现装客户端，未签名或发布。Windows 10、ARM64、机器级 UAC、实际客户端升级和素材清晰度待验收。

## 2026-12-31 · 模块 10 补充 · 轮播按钮默认透明

**已完成本地构建和隔离验证，待用户验收。**

- 安装与更新轮播页右上角默认只绘制白色最小化和关闭图标。鼠标悬停或按下时沿用主题底色，移出后恢复当前幻灯片。离屏测试在静态图和交叉淡化时核对按钮区域与页面对应像素，并检查两个按钮各自的悬停色。
- Windows 11 x64 Build 26300，192 DPI（200%）。VS 开发人员 PowerShell 下格式、Clippy、x64 和 i686 工作区测试通过，每种架构 66 项常规测试和一项针对临时应用的只读识别测试通过。原生、Ping 随附和离线 npm 归档的 CLI 均通过 `scripts/verify-cli.ps1`。
- 用临时安装包检查中文安装、更新及英文安装。将窗口对准实际指针，在中文更新页逐帧核对两个按钮分别悬停及移出后的颜色。回车启动、最小化和关闭，Alt+F4 取消确认、返回重试及按保存语言卸载均通过。截图见 `target/hover-pointer-1bd20080`。初次升级检查有一次未捕获目录错误弹窗，路径仍正确。清理临时应用后，单独重跑 `scripts/verify-upgrade.ps1 -MoveDirectory -LaunchOnFinish`，两种架构均通过旧版 NSIS 登记迁移、换目录、完成启动及卸载。
- 已将 CLI 和校验文件同步到 Ping 的 `codex/install-rs-upgrade` 工作区，CLI SHA-256 为 `00bc2c85baf37774e326da6e28cb832b9b05b912aea1e81d0ca5698da80c2bed`。使用最新的四张 1178 × 829 轮播图及原有 logo 重打 Dev 预览包。核对全部 175 个应用文件和 5 张安装器图片，截图与安装包见 Ping 的 `artifacts/installer-hover-final-5d2bf`。未覆盖本机 Ping，未签名或发布。Windows 10、ARM64、机器级 UAC 和实际客户端升级待验收。
