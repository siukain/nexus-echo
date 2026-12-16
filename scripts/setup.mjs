import {copyFileSync,existsSync,mkdirSync,constants} from 'node:fs';
if(!existsSync('.env'))copyFileSync('.env.example','.env',constants.COPYFILE_EXCL);
for(const dir of ['data','Pautas','logs','tmp'])mkdirSync(dir,{recursive:true});
console.log('Configuración preparada. Edita .env y consulta README.md. No se modificó una configuración existente.');
