import {execFileSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {readFileSync,writeFileSync,createReadStream} from 'node:fs';
import {resolve,basename} from 'node:path';

if (process.platform!=='darwin') throw Error('Se requiere macOS.');
const app=resolve('artifacts/release/Nexus Echo.app');
const {version,development}=JSON.parse(readFileSync(resolve(app,'Contents/Resources/bundle.json')));
if (development || !/^\d+\.\d+\.\d+$/.test(version)) throw Error('Paquete de distribución inválido.');
execFileSync('codesign',['--verify','--deep','--strict',app]);
const archive=resolve('artifacts','Nexus-Echo-'+version+'-macOS-'+process.arch+'.zip');
execFileSync('ditto',['-c','-k','--keepParent',app,archive]);
execFileSync('unzip',['-tq',archive]);
const hash=createHash('sha256');
for await (const chunk of createReadStream(archive)) hash.update(chunk);
writeFileSync(archive+'.sha256',hash.digest('hex')+'  '+basename(archive)+'\n');
console.log('ZIP verificado',archive);
