import {readFileSync,existsSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
const round=n=>Math.round(n*100)/100;
const mib=n=>round(n/1048576);
function rows(file) {
  // PowerShell CSV output. All columns have a fixed schema and no free text.
  const data=readFileSync(file,'utf8').replace(/^\uFEFF/,'').trim().split(/\r?\n/);
  const values=line=>line.split(',').map(s=>s.replace(/^"|"$/g,''));
  const names=values(data.shift());
  return data.map(line=>Object.fromEntries(values(line).map((value,i)=>[names[i],value])));
}
function group(values,key) {
  const result=new Map();
  for (const value of values) {
    const k=key(value);
    if(!result.has(k))result.set(k,[]);
    result.get(k).push(value);
  }
  return result;
}
function samples(records,mode) {
  const frames=[];
  const prev=new Map();
  for(const [ms,list] of group(records,r=>Number(r.ms))) {
    const s={ms,private:0,resident:0,cpu:0,dedicated:0,shared:0,byName:{}};
    for(const row of list) {
      if(mode==='gpu') {s.dedicated+=+row.dedicated; s.shared+=+row.shared; continue;}
      const name=row.name;
      s.byName[name]=(s.byName[name]??0)+Number(row.private);
      s.private+=+row.private; s.resident+=+row.resident;
      const cpu=Number(row.cpu_ms);
      if(prev.has(row.pid))s.cpu+=Math.max(0,cpu-prev.get(row.pid));
      else if(frames.length)s.cpu+=cpu;
      prev.set(row.pid,cpu);
    }
    frames.push(s);
  }
  return frames;
}
const mean=series=>series.reduce((n,v)=>n+v.private,0)/series.length;
const report=[];
const owned=new Set(["nexus-echo","capture-worker","pilot","codex-notices","conhost","ffmpeg","ffprobe","ffplay","node"]);
for(const dir of process.argv.slice(2)) {
  const raw=rows(join(dir,"samples.csv"));
  const ownedRows=raw.filter(r=>owned.has(r.name.toLowerCase()));
  const ownedIds=new Set(ownedRows.map(r=>r.run+":"+r.pid));
  const gpu=existsSync(join(dir,'gpu.csv'))?rows(join(dir,'gpu.csv')):[];
  const config=existsSync(join(dir,'config.json'))?JSON.parse(readFileSync(join(dir,'config.json'),'utf8')):{};
  for(const [run,records] of group(ownedRows,r=>r.run)){
    const durationFile=join(dir,'run'+run,'duration.txt');
    const phases={};
    for(const [phase,lines] of group(records,r=>r.phase)) {
      const series=samples(lines);
      const peak=series.reduce((a,b)=>a.private>b.private?a:b);
      const span=series.at(-1).ms-series[0].ms;
      const gpuFrames=samples(gpu.filter(r=>r.run===run && r.phase===phase && ownedIds.has(run+":"+r.name.split("_")[1])),'gpu');
      const cpu=span>0?round(100*series.reduce((s,r)=>s+r.cpu,0)/span):null;
      phases[phase]={samples:series.length,seconds:round(span/1000),
        maxGapMs:Math.max(0,...series.slice(1).map((r,i)=>r.ms-series[i].ms)),
        privatePeakMiB:mib(peak.private),privateMeanMiB:mib(mean(series)),
        residentPeakMiB:mib(Math.max(...series.map(s=>s.resident))),cpuOneCorePct:cpu,
        gpuDedicatedPeakMiB:gpuFrames.length?mib(Math.max(...gpuFrames.map(s=>s.dedicated))):null,
        gpuSharedPeakMiB:gpuFrames.length?mib(Math.max(...gpuFrames.map(s=>s.shared))):null,
        peakContributorsMiB:Object.fromEntries(Object.entries(peak.byName).map(([k,n])=>[k,mib(n)])),
        processes:[...group(lines,r=>r.name).keys()]};
      if(span>120000) {
        phases[phase].firstSteadyMiB=mib(mean(series.filter(r=>r.ms-series[0].ms>15000 && r.ms-series[0].ms<45000)));
        phases[phase].lastSteadyMiB=mib(mean(series.filter(r=>series.at(-1).ms-r.ms>5000 && series.at(-1).ms-r.ms<35000)));
      }
    }
    const entry={run,config,duration:existsSync(durationFile)?Number(readFileSync(durationFile,'utf8').trim()):null,phases};
    report.push(entry);
    console.log(run,entry.duration, Object.entries(phases).map(([k,r])=>k+' '+r.privatePeakMiB+' MiB '+r.cpuOneCorePct+'%').join(' | '));
  }
}
writeFileSync(process.env.MC_REPORT_PATH||'resources.json', JSON.stringify(report,null,2)+'\n');

