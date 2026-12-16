import {execFileSync} from 'node:child_process';
import {writeFileSync} from 'node:fs';
import {join} from 'node:path';
const dir=process.argv[2];
const file=join(dir,'final.mp4');
const decode=(...options)=>execFileSync('ffmpeg',['-v','error','-i',file,...options,'pipe:1'],{maxBuffer:128*1024*1024});
const video=decode('-an','-vf','fps=15,crop=16:16,format=gray','-f','rawvideo');
const audio=decode('-vn','-ar','48000','-ac','1','-f','f32le');
const edges=(samples,unit,level)=>{
 const result=[]; let last=true;
 for(let i=0;i<samples;i++) {
   const current=level(i);
   if(current&&!last) result.push(Math.round(i*unit));
   last=current;
 }
 return result;
};
const v=edges(Math.floor(video.length/256),1000/15,i=>video[256*i]>180);
const a=edges(Math.floor(audio.length/1920),10,i=>{
 let peak=0;for(let j=0;j<480;j++)peak=Math.max(peak,Math.abs(audio.readFloatLE(1920*i+j*4)));
 return peak>0.04;
});
const duration=video.length/256*1000/15;
const matched=v.filter(t=>t>500&&t<duration-500).map(t=>{
 const at=a.reduce((best,p)=>Math.abs(p-t)<Math.abs(best-t)?p:best,Infinity);
 return {videoMs:t,audioMs:at,differenceMs:t-at};
});
console.log(JSON.stringify(matched));
writeFileSync(join(dir,'markers.json'),JSON.stringify(matched,null,2));
if (matched.length<3 || matched[0].videoMs>3000 || duration-matched.at(-1).videoMs>3000 ||
    matched.some((m,i)=>Math.abs(m.differenceMs)>150 || (i && m.videoMs-matched[i-1].videoMs>2200))) throw Error('No se acredita sincronía dentro de 150 ms');
