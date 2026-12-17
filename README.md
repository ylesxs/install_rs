# InstallRs

InstallRs 是面向 Windows 10 和 Windows 11 的安装向导，使用 Rust、Win32 和 GDI+。x86 和 x64 安装包均为单个 EXE，内置简体中文、英语及用于验收安装流程的示例文件。

## 系统与安装包

| 验收目标 | 安装包 |
| --- | --- |
| Windows 10 22H2 32 位 | x86 |
| Windows 10 22H2 64 位 | x64，或通过 WOW64 运行 x86 |
| Windows 11 x64 | x64，或通过 WOW64 运行 x86 |

Windows 11 的 x86 兼容指在 64 位系统上运行 32 位安装包。[微软架构说明](https://support.microsoft.com/en-us/windows/experience/compatibility/32-bit-and-64-bit-windows-frequently-asked-questions) · [WOW64](https://learn.microsoft.com/en-us/windows/win32/winprog64/running-32-bit-applications)

## 安装与卸载

1. 运行对应架构的安装包。在首页可直接开始安装，也可修改或浏览安装目录。说明文件、插画和示例程序会写入所选目录下的「示例包」。
2. 在完成页按需勾选「创建快捷方式」或「开机自启动」，再点击「完成」。两项默认未勾选。桌面快捷方式和当前用户登录时的启动入口都会打开已安装的示例说明。
3. 在 Windows「程序和功能」中选择「InstallRs 示例」或「InstallRs Sample」，名称取决于安装时选用的语言。卸载窗口显示目标目录，确认后显示进度和结果。程序会清理本次安装登记的入口及示例文件，保留用户添加的文件。

安装期间可点击右上角关闭按钮请求取消。目录无效或目标中已有同名示例包时，向导会弹框说明原因，可更换目录后重试。

## 界面主题

安装和卸载向导跟随 Windows「设置 → 个性化 → 颜色」中的应用模式。启动时使用当前浅色或深色配色，运行中切换会立即更新向导页面和控件，保留正在填写的内容及进度。读取不到应用模式时使用浅色。Windows 文件夹选择器和原生提示框由系统绘制。[Windows 应用颜色设置](https://learn.microsoft.com/en-us/windows/apps/develop/settings/settings-common#personalization---colors)

## 界面语言

安装器默认根据 Windows 显示语言选择翻译。可将 [配置示例](install-rs.ini.example) 保存成 EXE 同目录下的 `install-rs.ini`，并用 UTF-8 编码编辑。配置在启动安装器时读取。

```ini
language=en-US
```

`auto` 跟随系统，`zh-CN` 选择简体中文，`en-US` 选择英语。若要补充其他语言，可在 EXE 同目录新建像 `locales/fr-fr.ini` 这样的翻译文件，并设定 `language=fr-FR`。例如在其中填写 `button.install=Installer`。可参考 [简体中文资源](assets/locales/zh-CN.ini) 和 [英语资源](assets/locales/en-US.ini) 的键名和占位符。缺项先使用同语种的内置文本，再回退到简体中文。

安装时会保存使用的翻译，卸载时沿用该版本。Windows 文件夹选择器的系统导航使用 Windows 显示语言，向导会设置其标题和确认按钮。

## 开发与打包

准备 Rust x64 MSVC 工具链、Visual Studio C++ 工具和 Windows SDK。在 Visual Studio 的 x64 开发人员 PowerShell 中进入仓库根目录。

```powershell
cargo run --locked
```

在面向 x64 目标的开发人员 PowerShell 中打包 x64 版本。

```powershell
.\scripts\package-windows.ps1
```

在面向 x86 目标的开发人员 PowerShell 中打包 x86 版本。首次构建时添加 Rust 的 i686 目标。

```powershell
rustup target add i686-pc-windows-msvc
.\scripts\package-windows.ps1 -Architecture x86
```

脚本从 Cargo 读取版本号，在 `target\distribution` 下生成 `InstallRs-0.1.0-windows-x64.exe` 或 `InstallRs-0.1.0-windows-x86.exe`，以及 SHA-256 校验文件和许可副本。当前 0.1.0 候选包尚未签名。

## 验证状态

x86 和 x64 构建各通过 23 项 Rust 测试。Windows 11 x64 本机验证了两种安装包的安装、样例启动、卸载及 125% 和 200% 跨屏布局，也验证了自动选择中文和外部翻译缺项时的回退。Windows 10 x86 与 x64 实机验收、干净系统验收和实际登录触发自启动仍待验证。

- [开发计划](docs/development-plan.md)
- [开发记录](docs/development-log.md)
- [仓库开发约定](AGENTS.md)

## 许可证

[MIT](LICENSE)
