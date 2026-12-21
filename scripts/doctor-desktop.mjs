import {existsSync} from 'node:fs';
import {homedir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';

const localCargo = join(homedir(), '.cargo', 'bin', 'cargo.exe');
const cargo = process.env.CARGO || (process.platform === 'win32' && existsSync(localCargo) ? localCargo : 'cargo');

function check(name, ok, hint) {
  console.log(ok ? '✓' : '✗', name, ok ? '' : '— ' + hint);
  if (!ok) process.exitCode = 1;
}
function tool(command, args, hint) {
  const result = spawnSync(command, args, {encoding:'utf8', timeout:15000});
  check(result.status === 0 ? result.stdout.split('\n')[0] : command, result.status === 0, hint);
}
check('Node ' + process.versions.node, Number(process.versions.node.split('.')[0]) >= 24, 'Instala Node 24 para la memoria local.');
check(process.platform + '/' + process.arch, process.platform === 'darwin' ||
  (process.platform === 'win32' && process.arch === 'x64'), 'Usa npm run dev:web.');
tool(cargo, ['--version'], 'Instala Rust con rustup y verifica rust-toolchain.toml.');
if (process.platform === 'darwin') {
  const [major, minor] = spawnSync('sw_vers',['-productVersion'],{encoding:'utf8'}).stdout.trim().split('.').map(Number);
  check('macOS ' + major + '.' + minor, major > 14 || major === 14 && minor >= 2, 'Se necesita macOS 14.2 o superior.');
  tool('xcrun',['swiftc','--version'],'Comprueba la instalación de Xcode.');
  tool('xcrun',['--sdk','macosx','--show-sdk-path'],'Selecciona el SDK de macOS.');
}
for (const name of ['ffmpeg','ffprobe','ffplay']) {
  tool(name,['-version'],process.platform === 'darwin' ? 'Ejecuta brew install ffmpeg.' : 'Agrega FFmpeg al PATH.');
}
