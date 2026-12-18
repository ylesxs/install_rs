---
name: install-rs-pack
description: Build a standalone Windows installer from an application resource directory and package.conf using @ylesxs/install-rs-pack. Use for creating or automating x86 and x64 installer EXEs with the Node.js API or CLI.
---

# InstallRs Pack

在 Windows 上使用 Node.js 18 或更新版本。打包器来自项目已安装的 `@ylesxs/install-rs-pack`，也可以从本地构建的 npm 归档安装。参数 `arch` 支持 `x86` 和 `x64`，省略时生成 x64 安装包。

1. 确认资源目录、UTF-8 的 `package.conf` 和目标 EXE 路径。查看包内的 `package.conf.example`，其中的注释说明各参数的用途、默认值、路径基准和配色。保留用户已选择的产品信息、界面配置和架构。
2. `payload_dir` 相对于资源目录，`app_exe` 相对于 `payload_dir`。插画、轮播图和 `locales` 从资源目录读取。使用 `payload_dir=app` 时，安装内容取自 `app`，可把界面素材放在资源根目录的其他子目录。
3. 在 Node.js 自动化中调用 `pack()`，终端任务也可以直接运行 CLI。相对参数路径按当前工作目录解析。

```js
import { pack } from '@ylesxs/install-rs-pack';

const installerPath = await pack({
  resources: './resources',
  config: './package.conf',
  output: './out/MyAppSetup.exe',
  arch: 'x64',
});

console.log(installerPath);
```

CommonJS 使用 `const { pack } = require('@ylesxs/install-rs-pack')`。在 PowerShell 中可用以下命令。

```powershell
npx @ylesxs/install-rs-pack --resources .\resources --config .\package.conf --output .\out\MyAppSetup.exe --arch x64
```

`pack()` 成功后返回 EXE 的绝对路径。检查该文件已生成，再交付路径。原生打包错误可从 `error.stderr` 读取，目标已存在时保留已有 EXE 并报告冲突。生成的 EXE 已包含安装内容和打包配置，可单独交付。
