# InstallRs Pack

Generate an x86 or x64 Windows installer with your application files, configuration, and artwork embedded in one EXE. The package includes the Windows CLI and both installer templates. It runs on Windows with Node.js 18 or newer.

```powershell
npx @ylesxs/install-rs-pack --resources .\resources --config .\package.conf --output .\out\MyAppSetup.exe
```

Use `--arch x86` to generate a 32-bit installer. The default is `x64`. Copy the included `package.conf.example` to `package.conf` and use its comments to check field defaults, resource paths, and theme colors. The packer compresses individual resources when compression reduces their size. Distribute the generated `MyAppSetup.exe` to users.

Set `launch_on_finish=true` in `package.conf` to close the wizard and then start the application when the user clicks **Finish** after installation or an update. This option defaults to `false`. Set `app_exe` to an EXE in the payload, or use the default `<product_name>.exe`.

## Node.js API

Install the package in your project with `npm install @ylesxs/install-rs-pack`.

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

For CommonJS, use `const { pack } = require('@ylesxs/install-rs-pack')`. Paths are resolved from the current working directory. The promise resolves to the absolute installer path or rejects with the packaging error. A native build failure exposes the exit status in `error.code` and its message in `error.stderr`. Use a new output path for each build to preserve any existing installer.

## Agent skill

Load the bundled skill from `skills/install-rs-pack` in this package. It covers resource paths, programmatic and CLI usage, and checking the installer artifact. [SKILL.md](skills/install-rs-pack/SKILL.md)

See the [configuration reference](https://github.com/ylesxs/install_rs#用-cli-生成安装包) for the available fields.
