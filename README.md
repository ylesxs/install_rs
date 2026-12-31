# InstallRs

InstallRs 使用 Rust、Win32 和 GDI+ 构建 Windows 安装向导。打包 CLI 将应用文件、配置和界面资源内嵌到一个 x86 或 x64 的 EXE，方便直接分发给用户。

[安装流程](#安装流程) · [生成安装包](#用-cli-生成安装包) · [界面配色](#界面主题) · [开发与发布](#开发与打包)

## 安装流程

以下为 Windows 11 深色模式下的 x64 安装包实拍。点击图片可查看原图。

<table>
  <tr>
    <td align="center">
      <a href="docs/screenshots/install-welcome.png"><img src="docs/screenshots/install-welcome.png" width="280" alt="安装首页，可输入或浏览目标目录"></a>
      <br><strong>安装首页</strong>
    </td>
    <td align="center">
      <a href="docs/screenshots/install-progress.png"><img src="docs/screenshots/install-progress.png" width="280" alt="正在安装，窗口底部显示进度和百分比"></a>
      <br><strong>安装进度</strong>
    </td>
    <td align="center">
      <a href="docs/screenshots/install-complete.png"><img src="docs/screenshots/install-complete.png" width="280" alt="安装完成，可选择创建快捷方式和开机自启动"></a>
      <br><strong>安装完成</strong>
    </td>
  </tr>
  <tr>
    <td align="center">
      <a href="docs/screenshots/uninstall-confirm.png"><img src="docs/screenshots/uninstall-confirm.png" width="280" alt="卸载确认，可选择卸载或取消"></a>
      <br><strong>卸载确认</strong>
    </td>
    <td align="center">
      <a href="docs/screenshots/uninstall-progress.png"><img src="docs/screenshots/uninstall-progress.png" width="280" alt="正在卸载，窗口底部显示进度和百分比"></a>
      <br><strong>卸载进度</strong>
    </td>
    <td align="center">
      <a href="docs/screenshots/uninstall-complete.png"><img src="docs/screenshots/uninstall-complete.png" width="280" alt="卸载完成，可关闭卸载向导"></a>
      <br><strong>卸载完成</strong>
    </td>
  </tr>
</table>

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
  images/                  可选的启动占位图和安装向导插画
  slides/                  可选的安装进度图片
  locales/                 可选的语言文件
package.conf
```

```powershell
.\target\distribution\install-rs-pack.exe --resources .\resources --config .\package.conf --output .\out\MyAppSetup.exe --arch x64
```

`--arch` 默认为 `x64`，可指定 `x86`。CLI 将 `package.conf` 中的设置和资源嵌入 `MyAppSetup.exe`，发布时只需分发生成的 EXE。资源在打包时逐文件压缩，只保留比原文件更小的压缩结果。安装时自动解压。

发布后可在 Windows 上使用 Node.js 18 或更新版本运行 `@ylesxs/install-rs-pack`。npm 包自带原生 CLI 和两种模板。

```powershell
npx @ylesxs/install-rs-pack --resources .\resources --config .\package.conf --output .\out\MyAppSetup.exe --arch x64
```

Node.js 项目也可以调用异步的 `pack({ resources, config, output, arch })`，获取生成的 EXE 绝对路径。npm 包随附适合 agent 调用的说明。[函数式 API](packages/install-rs-pack/README.md#nodejs-api) · [Agent skill](packages/install-rs-pack/skills/install-rs-pack/SKILL.md)

配置键使用以下小写写法。

| 配置项 | 含义 |
| --- | --- |
| `product_name` | 窗口标题、安装与更新的目录页和完成页图标下方、Windows 卸载列表中的产品名，默认 `InstallRs App` |
| `app_name` | 安装 EXE 文件属性中的应用名。可留空，默认 `InstallRs` |
| `app_guid` | 当前用户的固定卸载登记键，可填 GUID 或产品标识。省略时按安装实例生成 |
| `upgrade` | 默认关闭。`electron-nsis` 允许按旧安装身份原地替换 Electron 应用，要求显式填写 `app_guid` 和根目录下的 `app_exe` |
| `compression` | 默认 `zlib`（6 级）。设置 `zstd` 后以 Zstandard 10 级压缩各文件，并写入帧校验和。两种模式均保留压缩后没有缩小的原文件 |
| `install_folder` | 安装目标下的应用子目录，默认使用合法的产品名作为目录名 |
| `default_install_path` | 安装首页预填的路径，支持绝对路径和 `%LOCALAPPDATA%` 等 Windows 环境变量。默认 `%LOCALAPPDATA%\{product_name}`，设置了 `install_folder` 时使用该目录名 |
| `app_exe` | 相对于 `payload_dir` 的应用入口。省略时优先查找 `产品名.exe`。找不到同名文件或显式填写 `app_exe=` 时，入口打开安装目录。打包时从该 EXE 继承安装包图标，没有可用图标时使用默认图标 |
| `launch_on_finish` | 默认 `false`。设为 `true` 后，首次安装或更新成功时点击「完成」会关闭向导，再启动应用。应用入口必须是包内的 EXE，可显式配置 `app_exe` 或按产品名查找 |
| `product_version` | Windows 卸载列表显示的版本号，默认使用安装器版本 |
| `product_publisher` | Windows 卸载列表显示的发布商，可留空 |
| `payload_dir` | 相对于资源目录的应用子目录，默认 `.` 表示整个资源目录。设为 `app` 时只安装该目录的内容 |
| `language` | 界面语言。默认 `auto`，也可用 `zh-CN`、`en-US` 或内嵌的其他语言 |
| `welcome_image` | 安装向导主插画，路径相对于资源目录。可使用 PNG 或 JPEG，缺省时显示内置插画 |
| `loading_image` | 安装向导初始化期间显示的插画，填写相对于资源目录的 PNG 或 JPEG 路径 |
| `progress_images` | 安装和更新时铺满窗口的幻灯片路径，相对于资源目录，用 `\|` 分隔 |
| `progress_images.<语言标签>` | 指定界面语言的轮播图，例如 `progress_images.zh-CN` 和 `progress_images.en` |
| `progress_interval_ms` | 两张进度图片的切换间隔，默认 3000 毫秒 |

有 `app_name` 时，安装 EXE 的 `ProductName` 取该值，`FileDescription` 在其后加 ` Setup`，`OriginalFilename` 在其后加 `-<版本>-windows-x86.exe` 或 `-<版本>-windows-x64.exe`。

`default_install_path=%LOCALAPPDATA%\Programs` 与 `install_folder=MyApp` 组合后安装到 `%LOCALAPPDATA%\Programs\MyApp`。所选目录本身以 `MyApp` 结尾时，直接使用该目录。快捷方式和开机自启动按完成页的勾选设置，并使用配置的应用入口。[Windows 环境变量展开](https://learn.microsoft.com/en-us/windows/win32/api/processenv/nf-processenv-expandenvironmentstringsw)

默认情况下，填写 `app_guid` 后，同一 Windows 用户的该产品使用 `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\<app_guid>`。同名登记已存在时，安装器保留原有登记和应用文件。版本和发布商分别写入 `DisplayVersion` 和 `Publisher`。[Windows 卸载登记字段](https://learn.microsoft.com/en-us/windows/win32/msi/uninstall-registry-key)

### 从 Electron NSIS 升级和更改安装目录

Ping 的 Windows 配置同时使用 `compression=zstd` 和 `upgrade=electron-nsis`。Zstd 包使用 `InstallRsBundle3` 文件尾标识，安装器内置解压器。默认 zlib 包沿用 `InstallRsBundle2`。压缩方式不影响安装标识和已安装的文件清单，旧版 zlib 安装可直接升级。

从 0.1.4 起，`upgrade=electron-nsis` 支持 Ping 自定义 NSIS 的 `uninst.exe` 和 electron-builder 的 `Uninstall <应用>.exe`。沿用旧版 GUID、显示名和主程序名。安装器检查 HKLM 64/32 位视图和 HKCU 下的卸载登记，核对旧 `Software\<GUID>\InstallLocation`、卸载命令、主程序和 `resources\app.asar`。发现重复或不匹配的登记会停止。升级和卸载机器级安装时会请求管理员权限。

识别到唯一匹配的安装后，向导在图标下方显示应用名称，并预填原安装路径。可手动编辑完整路径，或点击「更换目录」打开系统文件夹选择器。选中空目录时直接使用它。选中盘符或已有文件的父目录时，向导会在输入框中补上应用子目录，例如选择 `D:\` 后显示 `D:\Ping Chat Dev`。选中原安装目录或目录名已与应用目录名相同时，保留所选路径。

输入框显示最终安装目录，可继续修改。除原目录外，目标须是空目录或尚未创建的本地目录，不能和原目录互相包含。目录错误时弹窗提示并保留输入。确认路径后点击底部的「开始更新」。

点击「开始更新」后，安装器在目标盘暂存新文件，再按原主程序的完整路径请求应用正常退出，包括隐藏到托盘的 Electron 窗口。其他目录的同名程序不受影响。安装器最多等待 12 秒，不强制结束进程。若应用拒绝退出、超时或文件仍被占用，向导会提示手动退出。关闭应用后点击「重试」沿用已确认的路径。

修改路径时，安装器在原盘备份可确认归属的旧文件，在目标盘安装新文件，同时更新卸载登记、可识别的快捷方式与自启动项。旧目录中的用户文件留在原位。原目录已空时会尝试移除该目录。

提交时备份待替换文件，更新原卸载项指向 `Uinstall.exe`。文件占用或登记失败时尝试恢复。首次迁移以新负载的相对路径和匹配的旧卸载程序为替换范围，旧版未列清单的其他文件会保留。后续升级按 InstallRs 记录清理过期应用文件，遇到新路径与用户文件冲突时回滚。此模式允许同版本重装，不比较版本高低。

首次安装使用当前用户范围，点击「完成」时添加开始菜单入口。升级沿用可识别的桌面和启动项选择。应用数据目录不参与迁移。

Ping 的 Windows 包启用了 `launch_on_finish=true`。首次安装和更新成功后，点击「完成」会立即隐藏向导并保存快捷方式和开机自启动选项。保存失败时恢复完成页，方便重试。保存成功后先关闭向导，再从最终安装目录启动应用一次，工作目录为入口 EXE 所在目录。直接关闭窗口、取消或卸载不会触发启动。若启动失败，独立弹窗会提示手动打开应用，已完成的安装会保留。

## 安装与卸载

1. 运行 CLI 生成的对应架构安装包。在首页可直接开始安装，也可修改或浏览安装目录。安装包将应用文件写入 `install_folder` 指定的子目录。
2. 在完成页按需勾选「创建快捷方式」或「开机自启动」，再点击「完成」。全新安装时两项默认未勾选。
3. 双击安装目录中的 `Uinstall.exe`，或在 Windows「程序和功能」中按产品名选择卸载。向导会询问「是否卸载此应用？」，默认选中「取消」。点击「卸载」后显示进度和结果。程序清理登记的应用文件及入口，保留用户添加的文件。

卸载助手从临时目录运行。应用文件和卸载登记已清理后，如果其他进程仍占用安装根目录，卸载助手会短暂重试。目录仍被占用时会保留该目录并显示「卸载完成」。应用文件被占用而无法删除时，向导会提示失败，关闭占用程序后可重试。

应用负载根目录中的 `Uinstall.exe` 文件名由安装器保留。已有同名文件或目录时，打包器会提示冲突。

安装和更新期间可点击右上角关闭按钮或按 `Alt+F4` 请求取消。目录无效或安装目标中已有同名目录时，向导会弹框说明原因，可更换目录后重试。

## 界面主题

安装、更新和卸载向导切换页面时，会预先绘制新页面，先淡出原来的文字和控件，再淡入新内容。卸载各页的插画固定在左侧。Windows 关闭动画效果时，向导直接显示新页面。

安装和卸载向导跟随 Windows「设置 → 个性化 → 颜色」中的应用模式，使用整窗渐变背景。启动时使用当前浅色或深色配色，运行中切换会立即更新向导页面和控件，保留正在填写的内容及进度。读取不到应用模式时使用浅色。Windows 文件夹选择器和原生提示框由系统绘制。[Windows 应用颜色设置](https://learn.microsoft.com/en-us/windows/apps/develop/settings/settings-common#personalization---colors)

在 `package.conf` 中用 `theme.light.` 或 `theme.dark.` 开头的键修改自绘界面颜色，颜色值用 `#RRGGBB`。打包时颜色配置随 EXE 嵌入，卸载沿用安装时保存的配色。省略某一项或颜色值无法识别时，该项使用当前模式的内置值。已有浅色和深色方案的完整默认值见 [配置示例](package.conf.example)。

```ini
theme.light.background_top=#E8FFF5
theme.light.background_bottom=#FFFFFF
theme.light.accent=#067A56
theme.light.progress_track=#D9F3E9
theme.light.progress_fill=#159270
```

| 配色部分 | `theme.light.` 或 `theme.dark.` 后的键 |
| --- | --- |
| 窗口渐变 | `background_top`、`background_bottom` |
| 主按钮 | `accent`、`accent_hover`、`accent_pressed`、`accent_text` |
| 次按钮及浏览按钮 | `secondary`、`secondary_active`、`control_text` |
| 进度条 | `progress_track`、`progress_fill`，其中进度百分比也使用 `progress_fill` |
| 界面文字 | `text`、`detail_text`、`error_text` |
| 目录输入框和复选框 | `field`、`field_border`、`field_focus`、`checkbox_border`、`checkbox_tick`。勾选时用 `accent` 作底色 |
| 标题栏按钮 | `caption_icon`、`minimize_active`、`close_active`、`close_active_icon` |

## 界面语言

安装器默认根据 Windows 显示语言选择翻译。打包时在 `package.conf` 中设置 `language`，并将自定义翻译放在资源目录的 `locales` 下。

```ini
language=en-US
```

`auto` 跟随系统，`zh-CN` 选择简体中文，`en-US` 选择英语。例如使用 `locales/fr-fr.ini` 和 `language=fr-FR` 补充法语，可在翻译中填写 `button.install=Installer`。可参考 [简体中文资源](assets/locales/zh-CN.ini) 和 [英语资源](assets/locales/en-US.ini) 的键名和占位符。缺项先使用同语种的内置文本，再回退到简体中文。

安装时会保存使用的翻译，卸载时沿用该版本。Windows 文件夹选择器的系统导航使用 Windows 显示语言，向导会设置其标题和确认按钮。

## 安装插画与进度轮播

把自定义插画放在 `resources/images/welcome.png`，并在 `package.conf` 中设置 `welcome_image=images/welcome.png`。图片缺失或无法读取时显示内置插画。首次安装和更新时，目录页与完成页都在插画下方只显示 `product_name`。目录栏下方是底部居中的「开始安装」或「开始更新」按钮。

设置 `loading_image=images/loading.png` 可指定安装向导初始化期间的插画。图片从资源目录读取并随安装 EXE 内嵌。省略此项、图片缺失或无法读取时使用内置加载环。欢迎页和轮播资源准备好后会自动进入安装首页。[内置加载图](assets/loading.png)

安装和更新的进度页共用轮播图配置。一个安装包可以包含多种语言的图片，`language=auto` 时跟随 Windows 显示语言，也可用 `language` 指定界面语言。列表用 `|` 分隔，可混用 PNG 和 JPEG，路径从资源目录解析。

```ini
language=auto
progress_images=slides/01.png|slides/02.jpg
progress_images.zh-CN=slides/zh/01.png|slides/zh/02.jpg
progress_images.en=slides/en/01.png|slides/en/02.jpg
progress_images.en-US=slides/us/01.png|slides/us/02.jpg
progress_interval_ms=3000
```

语言标签忽略大小写，`zh_CN` 和 `zh-CN` 等效。安装器先匹配完整标签，再依次去掉末尾的子标签。例如 `en-GB` 先尝试 `progress_images.en-GB`，再尝试 `progress_images.en`。如果界面使用内置英文翻译，还会尝试 `progress_images.en-US`。未命中时回退至通用的 `progress_images`。原有配置只填通用列表即可。

每组跳过缺失或损坏的图片，整组不可用才尝试下一组。只播放第一组有效图片，不混合不同语言的列表。使用 `payload_dir=app` 时，可将 `slides` 与 `app` 放在同一级，让图片仅随安装包分发。

有可用图片时，幻灯片铺满整个安装器窗口，底部显示进度条和百分比。右上角的最小化和关闭按钮默认只显示白色图标，鼠标移入时显示底色，移出后恢复透明。可拖动顶部空白区域移动窗口，点击关闭按钮或按 `Alt+F4` 可请求取消。建议使用 **1200 × 840 像素（10:7）** 的图片，重要内容请避开右上角约 160 × 88 像素和底部约 120 像素的区域。其他比例的图片会等比缩放并居中裁切，宽图裁左右，长图裁上下。

多张图片按列表顺序循环，切换时交叉淡化。间隔单位为毫秒，默认 3000。单张图片静态铺满窗口。未配置或没有有效图片时，保留带主插画、说明和标题栏按钮的普通进度页。退出进度页时停止轮播，卸载界面不使用幻灯片。

## 仓库结构

| 目录 | 职责 |
| --- | --- |
| `crates/installer` | Windows 安装器，`src/ui` 包含界面和向导状态，`src/installation` 包含路径选择、安装、Windows 集成和卸载 |
| `crates/bundle` | 共享封包库，负责配置、资源索引和 EXE 内嵌数据读写 |
| `crates/packer` | 命令行打包器，内含 x86 和 x64 安装器模板 |
| `packages/install-rs-pack` | npm workspace 中的 Windows 打包器分发包 |
| `assets` | 内置图片和翻译 |

在根目录运行 `cargo test --workspace --locked` 验证整个工作区。

## 开发与打包

准备 Rust x64 MSVC 工具链、Visual Studio C++ 工具和 Windows SDK。在面向 x64 目标的 Visual Studio 开发人员 PowerShell 中进入仓库根目录并构建 x64 模板。

```powershell
.\scripts\package-windows.ps1
```

在面向 x86 目标的开发人员 PowerShell 中打包 x86 版本。首次构建时添加 Rust 的 i686 目标。

```powershell
rustup target add i686-pc-windows-msvc
.\scripts\package-windows.ps1 -Architecture x86
```

脚本从 Cargo 读取版本号，在 `target\distribution` 下生成 `InstallRs-0.1.4-windows-x64.exe` 或 `InstallRs-0.1.4-windows-x86.exe` 安装器模板，以及 SHA-256 校验文件和许可副本。直接运行模板时会提示使用打包器生成安装包。当前 0.1.4 候选包尚未签名。

生成两种架构的模板后，在面向 x86 目标的开发人员 PowerShell 中构建自带模板的打包 CLI。

```powershell
.\scripts\package-cli.ps1
```

脚本在 `target\distribution` 下生成 `install-rs-pack.exe` 和 SHA-256 校验文件。CLI 内含两种安装器模板，可复制到其他目录单独使用。

可以先运行 CLI 验证脚本，检查 x86 和 x64 安装包的架构、文件属性及内嵌内容。

```powershell
.\scripts\verify-cli.ps1 -Cli .\target\distribution\install-rs-pack.exe
```

在 Windows 交互桌面运行 `scripts/verify-upgrade.ps1 -Cli .\target\distribution\install-rs-pack.exe`，用随机 GUID 和临时目录验证两种旧登记、确认原目录、按钮布局、占用回滚、重试、再次升级和卸载。加 `-MoveDirectory` 会覆盖目录校验、改到空目录、再迁移到系统临时目录下的新路径、快捷方式更新和用户文件保留。当前用户范围还会用系统目录选择器验证选中非空父目录后回填应用子目录。脚本用系统 .NET Framework 编译临时 x86 托盘测试程序，检查同名进程隔离、拒绝关闭和手动退出提示。默认用 HKCU，在管理员 x64 PowerShell 加 `-Machine` 可验证 HKLM。可选的 `-OldAppDirectory`、`-AppDirectory` 和 `-Executable` 指定旧、新 x64 应用目录和主程序文件名。脚本不会启动这两个目录中的客户端。主要测试文件保存在 `target/upgrade-*`。

默认两次升级都用 Zstd 包。可传入 `-PreviousCli` 指向支持自动升级的上一版 zlib 打包器。此时第一轮使用旧 CLI 和旧应用目录生成过渡包，第二轮改用新 CLI 和新应用目录，另外验证原安装标识和过期文件清理。

传入 `-LaunchOnFinish` 可用脚本生成的临时测试程序核对启动时机、启动次数、程序路径和工作目录。结合 `-MoveDirectory` 验证跨盘更新。省略此开关时检查默认不会启动。即使开启测试，脚本也不会为外部传入的应用目录启用自动启动。

验证安装流程时，准备应用资源目录和 `package.conf`，运行打包 CLI 并启动生成的 EXE。

```powershell
.\target\distribution\install-rs-pack.exe --resources .\resources --config .\package.conf --output .\out\MyAppSetup.exe --arch x64
.\out\MyAppSetup.exe
```

安装完成后检查目标目录中的应用文件，再通过该目录中的 `Uinstall.exe` 验证卸载。

## npm 打包与 GitHub 自动发布

生成原生 CLI 后，在仓库根目录生成 npm 归档。以当前版本为例，`@ylesxs/install-rs-pack` 的产物路径是 `target\distribution\ylesxs-install-rs-pack-0.1.4.tgz`。

```powershell
npm ci
npm run pack:npm
npm install -g .\target\distribution\ylesxs-install-rs-pack-0.1.4.tgz
install-rs-pack --help
```

推送到 `main`、提交拉取请求或手动运行时，工作流验证 Windows x86、x64 构建。工作流从实际生成的 npm 归档安装打包器并分别生成两种架构的安装包，同次运行的产物保存在 GitHub Actions 的 `install-rs-distribution` 中。[发布工作流](.github/workflows/release.yml)

包尚未在 npm 创建时，使用有权向 `@ylesxs` 发布的账号登录，再公开发布验证过的首版归档。[npm scope 包的公开发布](https://docs.npmjs.com/creating-and-publishing-scoped-public-packages/)

```powershell
npm login --registry https://registry.npmjs.org/
npm publish .\target\distribution\ylesxs-install-rs-pack-0.1.4.tgz --access public --ignore-scripts
```

首版发布后，在 npm 的 `@ylesxs/install-rs-pack` 包设置中添加 GitHub Trusted Publisher。仓库所有者填 `ylesxs`，仓库名填 `install_rs`，工作流文件名填 `release.yml`，环境名留空，并允许直接执行 `npm publish`。[npm 可信发布文档](https://docs.npmjs.com/trusted-publishers/)

发布后续版本时，同步更新根 `Cargo.toml` 的工作区版本和 `packages/install-rs-pack/package.json` 的版本，更新两份锁文件并提交。推送同版本的 `vMAJOR.MINOR.PATCH` 标签后，发布任务会校验并上传该次 Windows 构建验证过的 `.tgz`。

## 验证状态

x86 和 x64 构建已通过 Rust 测试及 Clippy 检查。在 Windows 11 x64 上用 CLI 生成两种架构的单文件包，移走打包输入后验证了内嵌翻译、配色、主插画和进度图片、安装文件哈希、默认路径、应用入口和产品信息登记。重复使用同一产品标识时验证了安装回滚，卸载时验证了用户文件保留及配色继承。

已在 Windows 11 x64 从 npm 归档离线安装打包器，并通过其命令打包、安装和卸载 x86 与 x64 应用。GitHub 托管运行及 npm 发布待配置后验证。

已验证 125% 和 200% 跨屏布局、浅深色渐变、自动选择中文和翻译缺项回退。Windows 10 x86 与 x64 实机验收、干净系统验收和实际登录触发自启动仍待验证。

- [开发计划](docs/development-plan.md)
- [开发记录](docs/development-log.md)
- [仓库开发约定](AGENTS.md)

## 许可证

[MIT](LICENSE)
