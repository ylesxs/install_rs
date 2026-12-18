# InstallRs 仓库开发约定

## 开发流程

- 从 [开发计划](docs/development-plan.md) 和 [开发记录](docs/development-log.md) 确认当前模块及验收状态。
- 用户安排了分模块开发。每轮完成当前模块的实现和验证后，将变更、实测结果及待验收事项写入开发记录。收到用户确认后再进入下一模块。
- 项目使用 Cargo workspace，面向 Windows 10 和 Windows 11 构建 x86 与 x64 MSVC 安装包。窗口和输入使用 Win32，绘制使用 GDI+。打包 CLI 也通过 npm workspace 分发。

## 代码位置

| 路径 | 职责 |
| --- | --- |
| [安装器界面](crates/installer/src/ui/) | 窗口消息、向导状态、DPI 布局、主题与绘制 |
| [安装与卸载](crates/installer/src/installation/) | 文件安装、回滚、应用启动和 Windows 集成 |
| [安装器配置](crates/installer/src/config.rs) · [语言加载](crates/installer/src/i18n.rs) · [内置翻译](assets/locales/) | 安装包配置、语言选择与翻译 |
| [封包库](crates/bundle/) · [打包 CLI](crates/packer/) | 内嵌资源索引、包格式和命令行打包 |
| [安装器构建脚本](crates/installer/build.rs) | 配置 Windows 清单资源 |
| [scripts/package-windows.ps1](scripts/package-windows.ps1) · [scripts/package-cli.ps1](scripts/package-cli.ps1) | 构建 x86 与 x64 安装器、内嵌模板构建打包 CLI 和生成校验文件 |
| [npm 工作区包](packages/install-rs-pack/) · [GitHub Actions](.github/workflows/release.yml) | 打包器的 npm 分发与自动发布 |

## 已验收的交互

- 保留自绘标题栏、贴近底部的进度条和安装期间关闭窗口时的取消确认。
- 目录错误用弹框提示。关闭弹框后保留路径，并将焦点移回目录输入框。
- 完成页用文字和复选框显示「创建快捷方式」与「开机自启动」。两项独立、默认未勾选，在点击「完成」时按选择应用于当前用户。
- 文件安装在后台运行。失败或取消时清理本次产生的文件。同名冲突及卸载流程都要保留原有文件和用户添加的文件。

## 验证

在 Visual Studio 的开发人员 PowerShell 中运行以下命令。

```powershell
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
```

验证打包时通过 `scripts/verify-cli.ps1 -Cli <打包器路径>` 检查 CLI 生成的两种架构安装包。实测安装和卸载时使用 CLI 生成的 EXE。

涉及界面时，核对受影响页面的键盘操作和 DPI 布局。涉及安装或卸载时，用临时安装目录核对重试、清理和已有文件保留。涉及发布时，使用 [README](README.md) 中的打包入口，并在开发记录中填写实测系统、显示缩放和待验收项。

验证 32 位构建时，在面向 x86 目标的开发人员 PowerShell 中运行 `cargo test --workspace --locked --target i686-pc-windows-msvc`。

新增或修改用户可见文本时，同步更新简体中文和英语资源中的键及占位符。修改语言流程时，验证缺项回退，以及卸载使用安装时保存的语言。
