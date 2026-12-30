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
