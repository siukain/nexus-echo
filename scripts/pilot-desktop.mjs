import {execFileSync} from 'node:child_process';
import {copyFileSync, existsSync, mkdirSync} from 'node:fs';
import {homedir} from 'node:os';
import {resolve, dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';

const localCargo = join(homedir(), '.cargo', 'bin', 'cargo.exe');
const cargo = process.env.CARGO || (process.platform === 'win32' && existsSync(localCargo) ? localCargo : 'cargo');

if (process.argv.includes('--windows') && process.platform !== 'win32') {
  throw Error('build:windows requiere Windows x64.');
}
if (process.platform === 'darwin') {
  const {app} = await import('./build-mac.mjs');
  if (!process.argv.includes('--build-only')) {
    // Launch Services associates the Dock tile with the signed bundle. Keep
    // direct execution for test profiles that depend on the caller's environment.
    if (process.env.GPUI_EVAL_PROFILE || process.env.GPUI_EVAL_PORT) {
      execFileSync(resolve(app, 'Contents/MacOS/nexus-echo'), {stdio: 'inherit'});
    } else {
      execFileSync('/usr/bin/open', ['-n', '-W', app], {stdio: 'inherit'});
    }
  }
  process.exit(0);
}
if (process.platform !== 'win32') throw Error('Usa npm run dev:web en esta plataforma.');

const root = fileURLToPath(new URL('../', import.meta.url));
const ui = resolve(root, 'tmp/nexus-echo');
const server = resolve(root, 'rust/app');
const options = {cwd: root, stdio: 'inherit'};
const exe = name => name + (process.platform === 'win32' ? '.exe' : '');
for (const [dir, bins] of [[server, ['pilot', 'codex-notices']], [ui, ['nexus-echo', 'capture-worker']]]) {
  execFileSync(cargo, ['build', '--locked', '--release', '--manifest-path', resolve(dir,'Cargo.toml'),
    '--target-dir', resolve(dir,'target'), ...bins.flatMap(name => ['--bin', name])], options);
}
if (!process.argv.includes('--build-only')) {
  const profile = process.env.GPUI_EVAL_PROFILE;
  const data = profile ? resolve(root, profile, 'data') : resolve(root, 'data');
  for (const [name, dir] of [['pilot', resolve(ui,'server-bin')], ['codex-notices', resolve(data,'codex-notices/bin')]]) {
    const output = resolve(dir,exe(name));
    mkdirSync(dirname(output), {recursive:true});
    copyFileSync(resolve(server,'target/release',exe(name)), output);
  }
  execFileSync(resolve(ui,'target/release',exe('nexus-echo')), [], options);
}
