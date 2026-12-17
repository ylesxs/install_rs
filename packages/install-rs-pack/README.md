# InstallRs Pack

Generate an x86 or x64 Windows installer with your application files, configuration, and artwork embedded in one EXE. The package includes the Windows CLI and both installer templates. It runs on Windows with Node.js 18 or newer.

```powershell
npx install-rs-pack --resources .\resources --config .\package.conf --output .\out\MyAppSetup.exe
```

Use `--arch x86` to generate a 32-bit installer. The default is `x64`. Start with the included `package.conf.example`. Distribute the generated `MyAppSetup.exe` to users.

See the [configuration reference](https://github.com/ylesxs/install_rs#用-cli-生成安装包) for the available fields.
