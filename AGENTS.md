# InstallRs 仓库开发约定

## 开发流程

- 从 [开发计划](docs/development-plan.md) 和 [开发记录](docs/development-log.md) 确认当前模块及验收状态。
- 用户安排了分模块开发。每轮完成当前模块的实现和验证后，将变更、实测结果及待验收事项写入开发记录。收到用户确认后再进入下一模块。
- 项目使用单一 Cargo 工程，面向 Windows 10 和 Windows 11 构建 x86 与 x64 MSVC 安装包。窗口和输入使用 Win32，绘制使用 GDI+。保留原生实现和单 EXE 发布方式。

## 代码位置

| 路径 | 职责 |
| --- | --- |
| [src/window.rs](src/window.rs) · [src/wizard.rs](src/wizard.rs) | 窗口消息、后台任务驱动和向导状态 |
| [src/layout.rs](src/layout.rs) · [src/paint.rs](src/paint.rs) | DPI 布局、标题栏和页面绘制 |
| [src/theme.rs](src/theme.rs) | Windows 应用颜色模式、变更通知和浅色、深色配色 |
| [src/config.rs](src/config.rs) · [src/slideshow.rs](src/slideshow.rs) | 安装包配置和安装进度图片轮播时序 |
| [src/bin/install-rs-pack.rs](src/bin/install-rs-pack.rs) · [src/bundle.rs](src/bundle.rs) · [src/receipt.rs](src/receipt.rs) | 命令行打包、内嵌资源索引和已安装文件记录 |
| [src/i18n.rs](src/i18n.rs) · [assets/locales](assets/locales) | 语言配置、内置翻译及已安装的语言记录 |
| [src/directory.rs](src/directory.rs) · [src/install.rs](src/install.rs) | 路径校验、目录选择、文件安装和回滚 |
| [src/integration.rs](src/integration.rs) · [src/maintenance.rs](src/maintenance.rs) | 当前用户的 Windows 集成、示例启动和卸载 |
| [build.rs](build.rs) | 为开发、测试和发布构建配置 Windows 清单资源 |
| [scripts/package-windows.ps1](scripts/package-windows.ps1) · [scripts/package-cli.ps1](scripts/package-cli.ps1) | 构建 x86 与 x64 安装器、内嵌模板构建打包 CLI 和生成校验文件 |

## 已验收的交互

- 保留自绘标题栏、贴近底部的进度条和安装期间关闭窗口时的取消确认。
- 目录错误用弹框提示。关闭弹框后保留路径，并将焦点移回目录输入框。
- 完成页用文字和复选框显示「创建快捷方式」与「开机自启动」。两项独立、默认未勾选，在点击「完成」时按选择应用于当前用户。
- 文件安装在后台运行。失败或取消时清理本次产生的文件。同名冲突及卸载流程都要保留原有文件和用户添加的文件。

## 验证

在 Visual Studio 的开发人员 PowerShell 中运行以下命令。

```powershell
cargo fmt -- --check
cargo test --locked
cargo clippy --all-targets --all-features --locked -- -D warnings
```

涉及界面时，核对受影响页面的键盘操作和 DPI 布局。涉及安装或卸载时，用临时安装目录核对重试、清理和已有文件保留。涉及发布时，使用 [README](README.md) 中的打包入口，并在开发记录中填写实测系统、显示缩放和待验收项。

验证 32 位构建时，在面向 x86 目标的开发人员 PowerShell 中运行 `cargo test --locked --target i686-pc-windows-msvc`。

新增或修改用户可见文本时，同步更新简体中文和英语资源中的键及占位符。修改语言流程时，验证缺项回退，以及卸载使用安装时保存的语言。
