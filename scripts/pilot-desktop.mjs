import {execFileSync} from 'node:child_process';
import {copyFileSync, mkdirSync} from 'node:fs';
import {resolve, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const ui = resolve(root, 'tmp/nexus-echo');
const server = resolve(root, 'rust/app');
const options = {cwd: root, stdio: 'inherit'};
const exe = name => name + (process.platform === 'win32' ? '.exe' : '');
for (const [dir, bins] of [[server, ['pilot', 'codex-notices']], [ui, ['nexus-echo', 'capture-worker']]]) {
  execFileSync('cargo', ['build', '--locked', '--release', '--manifest-path', resolve(dir,'Cargo.toml'),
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
