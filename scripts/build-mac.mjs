import {execFileSync} from 'node:child_process';
import {copyFileSync, renameSync, mkdirSync, readFileSync, writeFileSync, realpathSync} from 'node:fs';
import {resolve, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';

if (process.platform !== 'darwin') throw Error('build:mac requiere macOS y Xcode.');
const root = fileURLToPath(new URL('../', import.meta.url));
const ui = resolve(root, 'tmp/nexus-echo');
const server = resolve(root, 'rust/app');
const swift = resolve(ui, 'src/platform/macos');
const {version} = JSON.parse(readFileSync(resolve(root,'package.json')));
const release = process.argv.includes('--release');
const mode = release ? 'release' : 'debug';
const identity = release ? process.env.NEXUS_SIGN_IDENTITY || '-' : '-';
const signed = identity !== '-';
const sign = target => run('codesign','--force','--sign',identity,
  ...(signed ? ['--options','runtime','--timestamp'] : []),target);
export const app = resolve(root, release ? 'artifacts/release/Nexus Echo.app' : 'artifacts/Nexus Echo.app');
const bin = resolve(app, 'Contents/MacOS');
const resources = resolve(app, 'Contents/Resources');
const run = (cmd, ...args) => execFileSync(cmd, args, {cwd: root, stdio: 'inherit'});
const programs = [[server, 'pilot', 'codex-notices'], [ui, 'nexus-echo', 'capture-worker']];
for (const [dir, ...names] of programs) {
  run('cargo', 'build', '--locked', ...(release ? ['--release'] : []), '--manifest-path', resolve(dir, 'Cargo.toml'),
    '--target-dir', resolve(dir,'target'), ...names.flatMap(name => ['--bin', name]));
}
const sources = ['CalendarReader','CaptureHelper','CaptureRun','SegmentAudio','SegmentEncoder','CaptureSize','SystemAudio',
  'MicrophoneSource','WindowSelector','WindowVideoSource'];
const calendarLogin=resolve(ui,'target',mode,'calendar-login');
run('xcrun','swiftc','-swift-version','5','-parse-as-library','-target',
  (process.arch === 'arm64' ? 'arm64' : 'x86_64') + '-apple-macosx14.2',
  '-module-cache-path',resolve(ui,'target/swift-oauth-cache'),'-O',
  resolve(swift,'CalendarOAuth.swift'),'-o',calendarLogin);
const helper = resolve(ui, 'target',mode,'meeting-capture-macos');
run('xcrun','swiftc','-swift-version','5','-target',
  (process.arch === 'arm64' ? 'arm64' : 'x86_64') + '-apple-macosx14.2',
  '-module-cache-path',resolve(ui,'target/swift-calendar-cache'),'-O',
  ...sources.map(name => resolve(swift,name+'.swift')), '-o',helper);
mkdirSync(bin,{recursive:true});
mkdirSync(resources,{recursive:true});
// Replace executable files without modifying the memory maps of a running build.
function installBinary(source, name) {
  const temp = resolve(bin, name + '.new-' + process.pid);
  copyFileSync(source, temp);
  renameSync(temp, resolve(bin,name));
}
for (const [dir, ...names] of programs) {
  for (const name of names) installBinary(resolve(dir,'target',mode,name),name);
}
installBinary(helper,'meeting-capture-macos');
installBinary(calendarLogin,'calendar-login');
const iconset = resolve(ui,'target',mode,'NexusEcho.iconset');
mkdirSync(iconset,{recursive:true});
for (const size of [16,32,128,256,512]) {
  for (const scale of [1,2]) {
    const pixels = String(size*scale);
    const file = 'icon_'+size+'x'+size+(scale===2?'@2x':'')+'.png';
    execFileSync('sips',['-z',pixels,pixels,resolve(root,'assets/NexusEcho.png'),'--out',resolve(iconset,file)]);
  }
}
run('iconutil','-c','icns',iconset,'-o',resolve(resources,'NexusEcho.icns'));
mkdirSync(resolve(resources,'src'),{recursive:true});
for (const name of ['transcription.py','audio_settings.py']) {
  copyFileSync(resolve(root,'services',name),resolve(resources,name));
}
for (const name of ['src/integrations.mjs','client_memory.mjs','client_memory_cli.mjs']) {
  copyFileSync(resolve(ui,name),resolve(resources,name));
}
// These are public desktop registrations. Never package a confidential web client.
const google=process.env.NEXUS_GOOGLE_CLIENT_ID?.trim()||'';
const outlook=process.env.NEXUS_MICROSOFT_CLIENT_ID?.trim()||'';
if(google && !/^[A-Za-z0-9-]+\.apps\.googleusercontent\.com$/.test(google)) throw Error('Invalid Google desktop ID');
if(outlook && !/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(outlook)) throw Error('Invalid Microsoft application ID');
const clients={google,outlook};
if(google && process.env.NEXUS_GOOGLE_DESKTOP_PUBLIC_SECRET) clients.googleDesktopSecret=process.env.NEXUS_GOOGLE_DESKTOP_PUBLIC_SECRET;
writeFileSync(resolve(resources,'calendar-clients.json'),JSON.stringify(clients));
writeFileSync(resolve(resources,'bundle.json'), JSON.stringify({version, development:!release,calendarWeb:{google:!!google,outlook:!!outlook}}));
// Finder launches apps without the terminal's Node version manager or Homebrew PATH.
const path = [...(release ? [] : [dirname(realpathSync(process.execPath))]), '/opt/homebrew/bin','/usr/local/bin',
  '/usr/bin','/bin','/usr/sbin','/sbin'].join(':');
const plist = resolve(app,'Contents/Info.plist');
writeFileSync(plist,JSON.stringify({
  CFBundleExecutable:'nexus-echo', CFBundleIdentifier:'local.nexusecho.desktop',
  CFBundleName:'Nexus Echo', CFBundleIconFile:'NexusEcho.icns', CFBundlePackageType:'APPL', CFBundleVersion:version,
  CFBundleShortVersionString:version, LSMinimumSystemVersion:'14.2',
  NSHighResolutionCapable:true, LSEnvironment:{PATH:path},
  NSCalendarsFullAccessUsageDescription:'Nexus Echo necesita leer los próximos eventos del calendario que elijas para preparar tus reuniones. No modifica tus eventos.',
  NSAudioCaptureUsageDescription:'Nexus Echo incluye el audio de la aplicación cuando activas esa opción.',
  NSMicrophoneUsageDescription:'Nexus Echo usa el micrófono para grabar tu voz en la reunión que inicies.'
}));
run('plutil','-convert','xml1',plist);
for (const name of ['pilot','codex-notices','capture-worker','meeting-capture-macos','calendar-login']) {
  sign(resolve(bin,name));
}
copyFileSync(resolve(root,'THIRD_PARTY_NOTICES.md'),resolve(resources,'THIRD_PARTY_NOTICES.md'));
sign(app);
run('codesign','--verify','--deep','--strict',app);
console.log('Nexus Echo',mode,signed ? 'Developer ID' : 'ad hoc',app);
