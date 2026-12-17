#!/usr/bin/env node

const { spawnSync } = require('node:child_process');
const { join } = require('node:path');

function main() {
  if (process.platform !== 'win32') {
    console.error('install-rs-pack runs on Windows.');
    return 1;
  }

  const executable = join(__dirname, 'install-rs-pack.exe');
  const result = spawnSync(executable, process.argv.slice(2), {
    stdio: 'inherit',
    windowsHide: true,
  });

  if (result.error) {
    console.error(`install-rs-pack: ${result.error.message}`);
    return 1;
  }

  return result.status ?? 1;
}

process.exitCode = main();
