# InstallRs

InstallRs 是面向 Windows 10 和 Windows 11 的中文安装向导，使用 Rust、Win32 和 GDI+。x86 和 x64 安装包均为单个 EXE，内置用于验收安装流程的示例文件。

## 系统与安装包

| 验收目标 | 安装包 |
| --- | --- |
| Windows 10 22H2 32 位 | x86 |
| Windows 10 22H2 64 位 | x64，或通过 WOW64 运行 x86 |
| Windows 11 x64 | x64，或通过 WOW64 运行 x86 |

Windows 11 的 x86 兼容指在 64 位系统上运行 32 位安装包。[微软架构说明](https://support.microsoft.com/en-us/windows/experience/compatibility/32-bit-and-64-bit-windows-frequently-asked-questions) · [WOW64](https://learn.microsoft.com/en-us/windows/win32/winprog64/running-32-bit-applications)

## 安装与卸载

1. 运行对应架构的安装包，选择安装目录并开始安装。说明文件、插画和示例程序会写入所选目录下的「示例包」。
2. 在完成页按需勾选「创建快捷方式」或「开机自启动」，再点击「完成」。两项默认未勾选。桌面快捷方式和当前用户登录时的启动入口都会打开已安装的示例说明。
3. 在 Windows「程序和功能」中选择「InstallRs 示例」并确认卸载。卸载会清理本次安装登记的入口及示例文件，保留用户添加的文件。

安装期间可点击右上角关闭按钮请求取消。目录无效或目标中已有同名示例包时，向导会弹框说明原因，可更换目录后重试。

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

x86 和 x64 构建各通过 18 项 Rust 测试。在 Windows 11 x64 本机实测了两个安装包的安装、样例启动、卸载及 125% 和 200% 跨屏布局，其中 x86 包通过 WOW64 运行。Windows 10 x86 与 x64 实机验收、干净系统验收和实际登录触发自启动仍待验证。

- [开发计划](docs/development-plan.md)
- [开发记录](docs/development-log.md)
- [仓库开发约定](AGENTS.md)

## 许可证

[MIT](LICENSE)
