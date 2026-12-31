const { copyFileSync } = require('node:fs');
const { join, resolve } = require('node:path');

const root = resolve(__dirname, '..');
const packageDirectory = join(root, 'packages', 'install-rs-pack');
const executable = join(root, 'target', 'distribution', 'install-rs-pack.exe');

try {
  copyFileSync(executable, join(packageDirectory, 'bin', 'install-rs-pack.exe'));
  copyFileSync(join(root, 'target', 'distribution', 'LICENSE'), join(packageDirectory, 'LICENSE'));
  copyFileSync(join(root, 'package.conf.example'), join(packageDirectory, 'package.conf.example'));
} catch (error) {
  console.error(`Unable to stage install-rs-pack: ${error.message}`);
  if (error.code === 'ENOENT' && error.path === executable) {
    console.error('Build the Windows CLI with scripts/package-cli.ps1 before packing the npm workspace.');
  }
  process.exitCode = 1;
}
