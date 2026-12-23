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
    if (file === 'gpu.csv' && values[3] === 'no-active-instance') sample.inactive = true;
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
  const intervals = rows => Math.max(0, ...rows.slice(1).map((p,i) => p.ms - rows[i].ms));
  const gpuMaxGapMs = gpuPoints.length ? Math.max(intervals(gpuPoints),
    gpuPoints[0].ms-points[0].ms,points.at(-1).ms-gpuPoints.at(-1).ms) : null;
  const max = (rows, field) => mib(Math.max(...rows.map(p => p[field])));
  return {
    samples: points.length, regularPeakMs: peak.ms, regularMiB: mib(peak.private),
    fastSamples: Number(count), fastMaxGapMs: Number(gap), fastMiB: mib(Number(bytes)),
    fastProcessCount: pids.split(' ').length, privateMiB: mib(privateBytes),
    cpuCorePercent: Number((100*points.reduce((sum,p)=>sum+p.cpuMs,0)/Math.max(1,points.at(-1).ms-points[0].ms)).toFixed(2)),
    residentMiB: max(points, 'resident'),
    gpuSamples: gpuPoints.length, gpuInactiveSamples: gpuPoints.filter(p=>p.inactive).length, gpuMaxGapMs,
    gpuSharedMiB: gpuPoints.length ? max(gpuPoints, 'shared') : null,
    gpuDedicatedMiB: gpuPoints.length ? max(gpuPoints, 'dedicated') : null,
    maxGapMs: intervals(points),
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
  const markersComplete = offsets.length>=300 && tones.length>=300;
  return {markersComplete, flashes: flashes.length, tones: tones.length, compared: offsets.length,
    firstMs: Math.round(offsets[0]), lastMs: Math.round(offsets.at(-1)),
    maxAbsMs: Math.ceil(Math.max(...offsets.map(Math.abs)))};
}

const persistent = config.encoder === 'pipe' && !config.native;
const segmentMs = persistent ? 1000 : 2000;
const perMinute = 60000/segmentMs;
const results = [];
for (let run=1; run<=3; run++) {
  const dir = 'run'+run;
  // Track both publication boundaries. Only validated journal records count before rename.
  const publishTimes = [['static-motion',0,64000/segmentMs],['capture',0,10*perMinute],['resume',10*perMinute,6000/segmentMs]].flatMap(([log,start,count])=>{
    const output = read(join(dir,log+'.log'));
    if (persistent) {
      assert.equal([...output.matchAll(/^persistent_encoder=\d+\r?$/gm)].length,1,log);
    }
    const matches = [...output.matchAll(/published=(\d+) tail_ms=(\d+) commit_ms=(\d+) recoverable_ms=(\d+) journal=([01])/g)];
    assert.equal(matches.length,count,log);
    return matches.map(([,seq,ms,commit,ready,journal],i)=>{
      assert.equal(Number(seq),start+i);
      assert(Number(ms)>=segmentMs-150);
      assert.equal(journal, persistent ? '1' : '0');
      assert(Number(ready)>=segmentMs-150 && Number(ready)<=Number(ms));
      return {manifest:Number(ms), commit:Number(commit), recoverable:Number(ready)};
    });
  });
  const maxTailMs = Math.max(...publishTimes.map(p=>p.recoverable));
  const maxManifestTailMs = Math.max(...publishTimes.map(p=>p.manifest));
  const maxCommitMs = Math.max(...publishTimes.map(p=>p.commit));
  for (const [folder,count] of [['static-motion',64000/segmentMs],['capture',606000/segmentMs]]) {
    const {segments} = JSON.parse(read(join(dir,folder,'manifest.json')));
    assert.equal(segments.length,count);
    segments.forEach((s,i) => {
      assert.equal(s.sequence,i);
      assert.equal(s.start_ms,i*segmentMs);
      assert.equal(s.end_ms,(i+1)*segmentMs);
      if (persistent) assert.equal(s.video_clock,true);
      const name = join(dir,folder,'anchor-'+String(i).padStart(8,'0')+'.json');
      const anchor = JSON.parse(read(name));
      assert.equal(anchor.sequence,i);
      assert.equal(anchor.media_start_ms,s.start_ms);
    });
  }
  const traces = read(join(dir,'trace.csv')).trim().split(/\r?\n/).map(line=>line.split(','));
  const phases = Object.fromEntries(['startup','idle','static-motion','capture','paused','resumed','recover','export','post']
    .map(name => [name,phaseStats(run+'/'+name,traces.find(row=>row[0]===name))]));
  // PeakJobMemoryUsed never resets during a run. Keep it separate from
  // per-phase samples (in particular, startup must not count as idle).
  const job = read(join(dir,'job.csv')).trim().split(/\r?\n/).map(row=>row.split(','));
  assert.deepEqual(job.map(([name])=>name),Object.keys(phases));
  let peak = 0, reserve = 0;
  for (const [name,raw,extra] of job) {
    const bytes = Number(raw);
    assert(Number.isSafeInteger(bytes) && bytes>0 && bytes>=peak, 'Invalid job counter');
    assert(Number.isSafeInteger(Number(extra)) && Number(extra)>=reserve, 'Invalid console reserve');
    reserve = Number(extra);
    phases[name].jobPeakToDateMiB = mib(bytes);
    peak = bytes;
  }
  const jobPeakMiB = mib(peak);
  const consoleReserveMiB = mib(reserve);
  const jobWithinBudget = peak + reserve <= 150 * 1048576;
  const duration = Number(read(join(dir,'duration.txt')).trim());
  assert(Math.abs(duration-606)<0.15);
  const sync = timing(join(root,dir,'final.mp4'));
  const peakMiB = Math.max(mib(peak+reserve),...Object.values(phases).map(p=>p.privateMiB));
  const sampledEverySecond = Object.values(phases).every(p=>p.maxGapMs<=1000 && p.fastMaxGapMs<=1000 &&
    p.gpuSamples>p.gpuInactiveSamples && p.gpuMaxGapMs<=1000);
  results.push({run,duration,phases,sync,maxTailMs,maxManifestTailMs,maxCommitMs,jobPeakMiB,consoleReserveMiB,jobWithinBudget,peakMiB,sampledEverySecond});
}
const workerSha256 = JSON.parse(read('bin/bundle.json')).sha256['capture-worker.exe'];
console.log(JSON.stringify({config,workerSha256,results},null,2));
if (results.some(r => !r.jobWithinBudget || !r.sampledEverySecond || r.maxTailMs>3000 || !r.sync.markersComplete || r.sync.maxAbsMs>150 ||
    Object.values(r.phases).some(p=>!p.observedWithinBudget))) process.exitCode=1;
