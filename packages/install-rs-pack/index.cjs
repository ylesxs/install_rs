const { execFile } = require('node:child_process');
const { join, resolve } = require('node:path');
const { promisify } = require('node:util');

const execFileAsync = promisify(execFile);
const executable = join(__dirname, 'bin', 'install-rs-pack.exe');

async function pack(options) {
  if (options === null || typeof options !== 'object' || Array.isArray(options)) {
    throw new TypeError('pack expects an options object.');
  }

  const { resources, config, output, arch = 'x64' } = options;
  for (const [name, value] of [['resources', resources], ['config', config], ['output', output]]) {
    if (typeof value !== 'string' || value.trim() === '') {
      throw new TypeError(`${name} must be a non-empty path string.`);
    }
  }
  if (arch !== 'x86' && arch !== 'x64') {
    throw new TypeError('arch must be x86 or x64.');
  }
  if (process.platform !== 'win32') {
    throw new Error('install-rs-pack runs on Windows.');
  }

  const outputPath = resolve(output);
  await execFileAsync(executable, [
    '--resources', resolve(resources),
    '--config', resolve(config),
    '--output', outputPath,
    '--arch', arch,
  ], { windowsHide: true });
  return outputPath;
}

exports.pack = pack;
