# InstallRs

InstallRs 是面向 Windows 10 和 Windows 11 的安装向导，使用 Rust、Win32 和 GDI+。打包 CLI 可把应用文件、语言和轮播资源内嵌到 x86 或 x64 的单个 EXE。

## 系统与安装包

| 验收目标 | 安装包 |
| --- | --- |
| Windows 10 22H2 32 位 | x86 |
| Windows 10 22H2 64 位 | x64，或通过 WOW64 运行 x86 |
| Windows 11 x64 | x64，或通过 WOW64 运行 x86 |

Windows 11 的 x86 兼容指在 64 位系统上运行 32 位安装包。[微软架构说明](https://support.microsoft.com/en-us/windows/experience/compatibility/32-bit-and-64-bit-windows-frequently-asked-questions) · [WOW64](https://learn.microsoft.com/en-us/windows/win32/winprog64/running-32-bit-applications)

## 用 CLI 生成安装包

准备资源目录和 UTF-8 的 `package.conf`。配置使用 `键=值`，可从 [打包配置示例](package.conf.example) 开始。

```text
resources/
  app/                     应用及其依赖
  slides/                  可选的安装进度图片
  locales/                 可选的语言文件
package.conf
```

```powershell
.\target\distribution\install-rs-pack.exe --resources .\resources --config .\package.conf --output .\out\MyAppSetup.exe --arch x64
```

`--arch` 默认为 `x64`，可指定 `x86`。命令生成 `MyAppSetup.exe`，发布时只需分发生成的 EXE。`package.conf` 和资源目录只在打包时读取。

配置键使用以下小写写法。

| 配置项 | 含义 |
| --- | --- |
| `product_name` | 窗口及 Windows 卸载列表中的产品名，默认 `InstallRs App` |
| `app_guid` | 当前用户的固定卸载登记键，可填 GUID 或产品标识。省略时按安装实例生成 |
| `install_folder` | 安装目标下的应用子目录，默认使用合法的产品名作为目录名 |
| `default_install_path` | 安装首页预填的路径，支持绝对路径和 `%LOCALAPPDATA%` 等 Windows 环境变量。默认 `%LOCALAPPDATA%\InstallRs` |
| `app_exe` | 相对于 `payload_dir` 的应用入口。省略时优先查找 `产品名.exe`。找不到同名文件或显式填写 `app_exe=` 时，入口打开安装目录 |
| `product_version` | Windows 卸载列表显示的版本号，默认使用安装器版本 |
| `product_publisher` | Windows 卸载列表显示的发布商，可留空 |
| `payload_dir` | 相对于资源目录的应用子目录，默认 `.` 表示整个资源目录。设为 `app` 时只安装该目录的内容 |
| `language` | 界面语言。默认 `auto`，也可用 `zh-CN`、`en-US` 或内嵌的其他语言 |
| `progress_images` | 相对于资源目录的轮播图片路径，用 `\|` 分隔 |
| `progress_interval_ms` | 两张进度图片的切换间隔，默认 3000 毫秒 |

`default_install_path=%LOCALAPPDATA%\Programs` 与 `install_folder=MyApp` 组合后安装到 `%LOCALAPPDATA%\Programs\MyApp`。默认路径本身以 `MyApp` 结尾时，直接使用该目录。快捷方式和开机自启动按完成页的勾选设置，并使用配置的应用入口。[Windows 环境变量展开](https://learn.microsoft.com/en-us/windows/win32/api/processenv/nf-processenv-expandenvironmentstringsw)

填写 `app_guid` 后，同一 Windows 用户的该产品使用 `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\<app_guid>`。同名登记已存在时，安装器保留原有登记和应用文件。版本和发布商分别写入 `DisplayVersion` 和 `Publisher`。[Windows 卸载登记字段](https://learn.microsoft.com/en-us/windows/win32/msi/uninstall-registry-key)

## 安装与卸载

1. 运行对应架构的安装包。在首页可直接开始安装，也可修改或浏览安装目录。生成的安装包将应用文件写入 `install_folder` 指定的子目录，示例安装包安装内置的「示例包」。
2. 在完成页按需勾选「创建快捷方式」或「开机自启动」，再点击「完成」。两项默认未勾选。
3. 在 Windows「程序和功能」中按产品名选择卸载。卸载窗口显示目标目录，确认后显示进度和结果。程序清理登记的应用文件及入口，保留用户添加的文件。

安装期间可点击右上角关闭按钮请求取消。目录无效或安装目标中已有同名目录时，向导会弹框说明原因，可更换目录后重试。

## 界面主题

安装和卸载向导跟随 Windows「设置 → 个性化 → 颜色」中的应用模式，使用整窗渐变背景。启动时使用当前浅色或深色配色，运行中切换会立即更新向导页面和控件，保留正在填写的内容及进度。读取不到应用模式时使用浅色。Windows 文件夹选择器和原生提示框由系统绘制。[Windows 应用颜色设置](https://learn.microsoft.com/en-us/windows/apps/develop/settings/settings-common#personalization---colors)

## 界面语言

安装器默认根据 Windows 显示语言选择翻译。打包时在 `package.conf` 中设置 `language`，并将自定义翻译放在资源目录的 `locales` 下。调试内置示例时，可把 [示例调试配置](install-rs.ini.example) 保存为 EXE 同目录下的 `install-rs.ini`。

```ini
language=en-US
```

`auto` 跟随系统，`zh-CN` 选择简体中文，`en-US` 选择英语。例如使用 `locales/fr-fr.ini` 和 `language=fr-FR` 补充法语，可在翻译中填写 `button.install=Installer`。可参考 [简体中文资源](assets/locales/zh-CN.ini) 和 [英语资源](assets/locales/en-US.ini) 的键名和占位符。缺项先使用同语种的内置文本，再回退到简体中文。

安装时会保存使用的翻译，卸载时沿用该版本。Windows 文件夹选择器的系统导航使用 Windows 显示语言，向导会设置其标题和确认按钮。

## 安装进度图片轮播

在打包配置中填写图片列表和切换间隔。列表用 `|` 分隔，可混用 PNG 和 JPEG，路径从资源目录解析。调试内置示例时可在 `install-rs.ini` 中填写同样的键，图片相对示例 EXE 所在目录解析。

```ini
progress_images=slides/01.png|slides/02.jpg
progress_interval_ms=3000
```

间隔单位为毫秒，默认 3000。进度页按列表顺序循环，保留图片的原始比例，切换时淡出当前图并淡入下一张。无法读取的图片会跳过，一张有效图片会静态展示，没有有效图片时使用内置插画。离开安装进度页时停止轮播。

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

生成两种架构的模板后，在面向 x86 目标的开发人员 PowerShell 中构建自带模板的打包 CLI。

```powershell
.\scripts\package-cli.ps1
```

脚本在 `target\distribution` 下生成 `install-rs-pack.exe` 和 SHA-256 校验文件。CLI 内含两种安装器模板，可复制到其他目录单独使用。

## 验证状态

x86 和 x64 构建各通过 31 项 Rust 测试及 Clippy 检查。在 Windows 11 x64 上用 CLI 生成两种架构的单文件包，移走打包输入后验证了内嵌翻译和进度图片、安装文件哈希、默认路径、应用入口和产品信息登记。重复使用同一产品标识时验证了安装回滚，卸载时验证了用户文件保留。

示例安装包已通过 125% 和 200% 跨屏布局、浅深色渐变、进度轮播、自动选择中文和翻译缺项回退验证。Windows 10 x86 与 x64 实机验收、干净系统验收和实际登录触发自启动仍待验证。

- [开发计划](docs/development-plan.md)
- [开发记录](docs/development-log.md)
- [仓库开发约定](AGENTS.md)

## 许可证

[MIT](LICENSE)
