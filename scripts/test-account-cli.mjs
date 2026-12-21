// Exercise the packaged sign-in pipe without calling a real CLI, account or keychain.
import {spawn} from 'node:child_process';
import {mkdtempSync,rmSync,writeFileSync,existsSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import assert from 'node:assert/strict';
const profile=mkdtempSync(join(tmpdir(),'nx-fake-login-'));
try{
  const fake=join(profile,'fixture');
  writeFileSync(fake,`#!/bin/sh
set -eu
[ "$CODEX_HOME" = "$NEXUS_DESKTOP_PROFILE/codex-session" ]
[ "$1" = "-c" ] && [ "$2" = 'cli_auth_credentials_store="keyring"' ] || exit 1
[ -z "\${OPENAI_API_KEY:-}" ]
case "$3 \${4:-}" in
"login status") [ -f "$CODEX_HOME/demo" ]; echo "Logged in using ChatGPT" >&2;;
"login ") touch "$CODEX_HOME/demo"; echo "do-not-forward";;
"logout ") rm "$CODEX_HOME/demo";;
*) exit 2;;
esac
`,{mode:0o700});
  const run=action=>new Promise((resolve,reject)=>{
    const child=spawn(process.argv[2],['--desktop-account'],{env:{PATH:'/bin:/usr/bin',HOME:profile,NEXUS_DESKTOP_PROFILE:profile,COPILOT_CODEX_BIN:fake,OPENAI_API_KEY:'test-only'},timeout:12000});
    let result='';
    child.stdout.on('data',s=>result+=s);
    child.on('error',reject);
    child.on('close',code=>{
      try{assert.equal(code,0);resolve(JSON.parse(result))}catch(e){reject(e)}
    });
    child.stdin.write(JSON.stringify({provider:'codex',action})+'\n');
  });
  assert.deepEqual(await run('login'),{codex:true});
  assert.ok(existsSync(join(profile,'codex-linked')));
  assert.deepEqual(await run('logout'),{codex:false});
  assert.ok(!existsSync(join(profile,'codex-linked')));
  assert.ok(!existsSync(join(profile,'.env.credentials')));
  console.log('OK · inicio y cierre de sesión de Codex con un ejecutable simulado');
}finally{rmSync(profile,{recursive:true,force:true})}
