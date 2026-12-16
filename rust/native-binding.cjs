const { readFileSync } = require('node:fs');
const { join } = require('node:path');

module.exports = function bindingPath(crate, base) {
  const directory = join(crate, 'target', 'node', process.platform + '-' + process.arch);
  let digest;
  try {
    digest = readFileSync(join(directory, 'current'), 'utf8').trim();
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
    return join(crate, base + '.node');
  }
  if (!/^[a-f0-9]{64}$/.test(digest)) throw new Error('Invalid Rust binding version');
  return join(directory, base + '-' + digest + '.node');
};
