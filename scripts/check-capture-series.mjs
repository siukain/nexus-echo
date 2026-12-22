import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';

const root = process.argv[2];
const read = name => readFileSync(join(root, name), 'utf8');
const config = JSON.parse(read('config.json'));
assert(config.fullSeries && config.seconds === 600 && config.runs === 3 && config.resume && config.markers);
const mib = bytes => Number((bytes / 1048576).toFixed(2));

// Export-Csv always quotes these numeric fields and fixed process names.
function samples(file, fields) {
  const result = new Map();
  const previous = new Map();
  const [header, ...lines] = read(file).trim().split(/\r?\n/);
  const keys = header.replaceAll('"', '').split(',');
  for (const line of lines) {
    const values = line.replaceAll('"', '').split(',');
    assert.equal(values.length, keys.length);
    const key = values.slice(0, 2).join('/');
    if (!result.has(key)) result.set(key, []);
    const phase = result.get(key);
    const ms = Number(values[2]);
    if (phase.at(-1)?.ms !== ms) phase.push({ms});
    const sample = phase.at(-1);
    if (file === 'samples.csv') {
      const pid = values[3];
      const cpu = Number(values[keys.indexOf('cpu_ms')]);
      const last = previous.get(pid);
      // Include only observed CPU deltas within this phase.
      sample.cpuMs = (sample.cpuMs ?? 0) + (last?.key === key ? Math.max(0, cpu-last.cpu) : 0);
      previous.set(pid, {key,cpu});
    }
    for (const field of fields) {
      const value = Number(values[keys.indexOf(field)]);
      assert(Number.isFinite(value) && value >= 0);
      sample[field] = (sample[field] ?? 0) + value;
    }
  }
  return result;
}

const memory = samples('samples.csv', ['private', 'resident']);
const gpu = samples('gpu.csv', ['dedicated', 'shared']);
function phaseStats(key, fast) {
  const points = memory.get(key);
  assert(points?.length, key);
  const peak = points.reduce((a,b) => a.private > b.private ? a : b);
  const [,count,gap,bytes,,pids] = fast;
  assert(Number(count)>0 && Number(gap)>=0 && Number(bytes)>0 && pids, key);
  const privateBytes = Math.max(peak.private,Number(bytes));
  const gpuPoints = gpu.get(key) ?? [];
  const max = (rows, field) => mib(Math.max(...rows.map(p => p[field])));
  return {
    samples: points.length, regularPeakMs: peak.ms, regularMiB: mib(peak.private),
    fastSamples: Number(count), fastMaxGapMs: Number(gap), fastMiB: mib(Number(bytes)),
    fastProcessCount: pids.split(' ').length, privateMiB: mib(privateBytes),
    cpuCorePercent: Number((100*points.reduce((sum,p)=>sum+p.cpuMs,0)/Math.max(1,points.at(-1).ms-points[0].ms)).toFixed(2)),
    residentMiB: max(points, 'resident'),
    gpuDedicatedMiB: gpuPoints.length ? max(gpuPoints, 'dedicated') : null,
    maxGapMs: Math.max(0, ...points.slice(1).map((p,i) => p.ms - points[i].ms)),
    observedWithinBudget: privateBytes <= (key.endsWith('/idle') ? 85 : 150) * 1048576
  };
}

function timing(file) {
  const decode = args => execFileSync('ffmpeg', ['-v','error','-xerror','-i',file,...args,'-'], {maxBuffer: 16*1024*1024});
  const video = decode(['-vf','fps=15,scale=1:1','-pix_fmt','gray','-f','rawvideo']);
  const audio = decode(['-ac','1','-ar','8000','-f','s16le']);
  const tones = [], flashes = [];
  let active = false;
  for (let i=0; i+160<=audio.length; i+=160) {
    let peak=0;
    for (let j=0; j<160; j+=2) peak=Math.max(peak, Math.abs(audio.readInt16LE(i+j)));
    if (peak>250 && !active) tones.push(i/16);
    active = peak>250;
  }
  for (let i=1; i<video.length; i++) {
    if (video[i]>125 && video[i-1]<=125) flashes.push(i*1000/15);
  }
  // Ignore incomplete pulses at the file boundaries and across the pause.
  const complete = ms => ms>500 && ms<605500 && Math.abs(ms-600000)>500;
  const offsets = flashes.filter(complete).map(t => t-tones.reduce((a,b) => Math.abs(t-b)<Math.abs(t-a) ? b : a));
  assert(offsets.length>=300 && tones.length>=300, 'Faltan marcadores');
  return {flashes: flashes.length, tones: tones.length, compared: offsets.length,
    firstMs: Math.round(offsets[0]), lastMs: Math.round(offsets.at(-1)),
    maxAbsMs: Math.ceil(Math.max(...offsets.map(Math.abs)))};
}

const results = [];
for (let run=1; run<=3; run++) {
  const dir = 'run'+run;
  // QPC sampled after the durable manifest replacement, before playback metadata.
  const publishTimes = [['static-motion',0,32],['capture',0,300],['resume',300,3]].flatMap(([log,start,count])=>{
    const matches = [...read(join(dir,log+'.log')).matchAll(/published=(\d+) tail_ms=(\d+)/g)];
    assert.equal(matches.length,count,log);
    return matches.map(([,seq,ms],i)=>{
      assert.equal(Number(seq),start+i);
      assert(Number(ms)>=1850);
      return Number(ms);
    });
  });
  const maxTailMs = Math.max(...publishTimes);
  for (const [folder,count] of [['static-motion',32],['capture',303]]) {
    const {segments} = JSON.parse(read(join(dir,folder,'manifest.json')));
    assert.equal(segments.length,count);
    segments.forEach((s,i) => {
      assert.equal(s.sequence,i);
      assert.equal(s.start_ms,i*2000);
      assert.equal(s.end_ms,(i+1)*2000);
      const name = join(dir,folder,'anchor-'+String(i).padStart(8,'0')+'.json');
      const anchor = JSON.parse(read(name));
      assert.equal(anchor.sequence,i);
      assert.equal(anchor.media_start_ms,s.start_ms);
    });
  }
  const traces = read(join(dir,'trace.csv')).trim().split(/\r?\n/).map(line=>line.split(','));
  const phases = Object.fromEntries(['startup','idle','static-motion','capture','paused','resumed','recover','export','post']
    .map(name => [name,phaseStats(run+'/'+name,traces.find(row=>row[0]===name))]));
  const duration = Number(read(join(dir,'duration.txt')).trim());
  assert(Math.abs(duration-606)<0.15);
  const sync = timing(join(root,dir,'final.mp4'));
  results.push({run,duration,phases,sync,maxTailMs});
}
const workerSha256 = JSON.parse(read('bin/bundle.json')).sha256['capture-worker.exe'];
console.log(JSON.stringify({config,workerSha256,results},null,2));
if (results.some(r => r.maxTailMs>3000 || r.sync.maxAbsMs>150 || Object.values(r.phases).some(p=>!p.observedWithinBudget))) process.exitCode=1;
