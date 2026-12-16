import {readdirSync,mkdirSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
mkdirSync('tmp',{recursive:true});
const files=readdirSync('src/voice').filter(n=>n.endsWith('.test.ts')).map(n=>'src/voice/'+n);
files.push('tests/copilot-codex.test.ts');
const result=spawnSync(process.execPath,['--import','tsx','--test',...files],{stdio:'inherit'});
process.exit(result.status??1);
