import {execFileSync} from 'node:child_process';
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import assert from 'node:assert/strict';

if (process.platform !== 'darwin') throw Error('Se requiere macOS.');
const app = resolve(process.argv.includes('--release') ? 'artifacts/release/Nexus Echo.app' : 'artifacts/Nexus Echo.app');
const bin = resolve(app,'Contents/MacOS');
const profile = mkdtempSync(resolve(tmpdir(),'nexus-test-'));
try {
  const options = {timeout:15000,encoding:'utf8',env:{...process.env,GPUI_EVAL_PROFILE:profile}};
  execFileSync('codesign',['--verify','--strict','--deep',app],options);
  assert.match(execFileSync(resolve(bin,'nexus-echo'),['--check-memory'],options),/NEXUS_MEMORY_READY/);
  const icon=execFileSync('plutil',['-extract','CFBundleIconFile','raw',resolve(app,'Contents/Info.plist')],options).trim();
  assert.equal(icon,'NexusEcho.icns');
  const usage=execFileSync('plutil',['-extract','NSCalendarsFullAccessUsageDescription','raw',resolve(app,'Contents/Info.plist')],options);
  assert.match(usage,/calendario/);
  const invalid=JSON.parse(execFileSync(resolve(bin,'meeting-capture-macos'),['--calendar'],{...options,input:'{"action":"invalid"}',stdio:['pipe','pipe','pipe']}));
  assert.equal(invalid.error,'invalid');
  execFileSync('iconutil',['-c','iconset',resolve(app,'Contents/Resources',icon),'-o',resolve(profile,'Check.iconset')],options);
  const textCheck = execFileSync(resolve(bin,'nexus-echo'),['--check-text'],options);
  assert.match(textCheck,/NEXUS_DOCK_ICON_READY/);
  assert.match(textCheck,/NEXUS_TRAY_READY/);
  assert.match(textCheck,/NEXUS_TEXT_READY/);
  const panelCheck = execFileSync(resolve(bin,'nexus-echo'),['--check-panel'],{...options, timeout:30000});
  assert.match(panelCheck,/NEXUS_PANEL_READY/);
  console.log('OK · seis cierres del copiloto con la ventana principal activa');
  for (const [name, command, args] of [['capture-worker','hello',[]],['meeting-capture-macos','shutdown',[profile]]]) {
    const input = JSON.stringify({version:1,command})+'\n';
    const event = JSON.parse(execFileSync(resolve(bin,name),args,{...options,input}));
    assert.equal(event.version,1);
    assert.equal(event.event,'ready');
  }
  const input = JSON.stringify({action:'clients',db:resolve(profile,'test.sqlite')});
  const result = execFileSync(process.execPath,[resolve(app,'Contents/Resources/client_memory_cli.mjs')],{...options,input});
  assert.deepEqual(JSON.parse(result),[]);
  const file=resolve(profile,'fixture.ics');
  writeFileSync(file,'BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20260601T090000Z\nSUMMARY:Demo\nEND:VEVENT\nEND:VCALENDAR');
  const rows=JSON.parse(execFileSync(process.execPath,[resolve(app,'Contents/Resources/client_memory_cli.mjs')],
    {...options,input:JSON.stringify({action:'integrations',provider:'ics',file,db:resolve(profile,'test.sqlite')})}));
  assert.equal(rows.rows[0].name,'Demo');
  const swift=resolve('tmp/nexus-echo/src/platform/macos');
  const oauth=resolve(profile,'calendar-oauth-test');
  execFileSync('xcrun',['swiftc','-swift-version','5','-D','OAUTH_TEST','-module-cache-path',resolve('tmp/nexus-echo/target/swift-oauth-cache'),
    resolve(swift,'CalendarOAuth.swift'),resolve(swift,'CalendarOAuthTests.swift'),'-o',oauth],{stdio:'inherit'});
  execFileSync(oauth,[],{...options,stdio:'inherit'});
  const invalidOAuth=JSON.parse(execFileSync(resolve(bin,'calendar-login'),[],{...options,input:'{}\n'}));
  assert.equal(invalidOAuth.error,'invalid');
  const test=resolve(profile,'audio-test');
  execFileSync('xcrun',['swiftc','-swift-version','5','-module-cache-path',resolve('tmp/nexus-echo/target/swift-cache'),
    ...['SystemAudio','SegmentAudio','CaptureSize','SystemAudioTests'].map(name=>resolve(swift,name+'.swift')),'-o',test],{stdio:'inherit'});
  execFileSync(test,[],{stdio:'inherit'});
  console.log('Firma, procesos de captura y memoria SQLite verificados.');
  execFileSync(process.execPath,['--test','tmp/nexus-echo/client_memory.test.mjs','tmp/nexus-echo/src/integrations.test.mjs'],{stdio:'inherit',env:options.env});
  execFileSync(process.execPath,['scripts/test-account-cli.mjs',resolve(bin,'pilot')],{stdio:'inherit'});
  execFileSync('cargo',['test','--locked','--manifest-path','rust/app/Cargo.toml','--lib','--bin','pilot','--','vault::','accounts::'],{stdio:'inherit',env:options.env});
  const cargo = ['test','--locked','--manifest-path','tmp/nexus-echo/Cargo.toml'];
  execFileSync('cargo',cargo,{stdio:'inherit',env:options.env});
  execFileSync('cargo',[...cargo,'--bin','nexus-echo','--','--ignored','isolated_server_restart'],
    {stdio:'inherit',env:{...options.env,NEXUS_TEST_SERVER:resolve(bin,'pilot')}});
} finally {
  rmSync(profile,{recursive:true,force:true});
}
