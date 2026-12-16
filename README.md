# InstallRs

InstallRs 是面向 Windows 11 x64 的中文安装向导，使用 Rust、Win32 和 GDI+。发布候选包为单个 EXE，内置用于验收安装流程的示例文件。

## 安装与卸载

1. 运行打包生成的 `InstallRs-0.1.0-windows-x64.exe`，选择安装目录并开始安装。说明文件、插画和示例程序会写入所选目录下的「示例包」。
2. 在完成页按需勾选「创建快捷方式」或「开机自启动」，再点击「完成」。两项默认未勾选。桌面快捷方式和当前用户登录时的启动入口都会打开已安装的示例说明。
3. 在 Windows「程序和功能」中选择「InstallRs 示例」并确认卸载。卸载会清理本次安装登记的入口及示例文件，保留用户添加的文件。

安装期间可点击右上角关闭按钮请求取消。目录无效或目标中已有同名示例包时，向导会弹框说明原因，可更换目录后重试。

## 开发与打包

准备 Rust x64 MSVC 工具链、Visual Studio C++ 工具和 Windows SDK。在 Visual Studio 的 x64 开发人员 PowerShell 中进入仓库根目录。

```powershell
cargo run --locked
```

使用打包脚本生成发布候选。

```powershell
.\scripts\package-windows.ps1
```

脚本从 Cargo 读取版本号，在 `target\distribution` 下生成版本化 EXE、SHA-256 校验文件和许可副本。分发时可一并提供这些文件。当前 0.1.0 候选包尚未签名。

## 验证状态

当前候选包已通过 18 项 Rust 测试，并在 Windows 11 x64 本机验证安装、样例启动、卸载及 125% 和 200% 跨屏布局。干净 Windows 环境验收和实际重新登录触发自启动仍待验证。

- [开发计划](docs/development-plan.md)
- [开发记录](docs/development-log.md)
- [仓库开发约定](AGENTS.md)

## 许可证

[MIT](LICENSE)
