import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';

function decode(file, start, ...args) {
  return execFileSync('ffmpeg', [
    '-v', 'error', '-xerror', '-copyts', '-ss', String(start), '-i', file,
    '-an', ...args, '-'
  ], {encoding: 'utf8', windowsHide: true});
}

// Compare decoded samples after the encoder settles, ignoring the first two
// frame differences. The synthetic clock starts at 10 s (smoke) or 32 s.
function motion(file, start) {
  const data = decode(file, start, '-frames:v', '6', '-vf',
    'fps=3,signalstats,metadata=print:key=lavfi.signalstats.YDIF:file=-', '-f', 'null');
  const samples = Array.from(data.matchAll(/YDIF=([^\s]+)/g), m => Number(m[1]));
  assert(samples.length >= 6);
  return samples.slice(3, 6).reduce((a, b) => a + b) / 3;
}

export function verifyMeetingMedia(root) {
  const file = join(root, 'meeting.mp4');
  const {mediaMs} = JSON.parse(readFileSync(join(root, 'seek.json'), 'utf8'));
  const frame = decode(file, mediaMs / 1000, '-frames:v', '1', '-f', 'framemd5');
  const [, num, den] = frame.match(/#tb 0: (\d+)\/(\d+)/);
  const [, pts] = frame.match(/^0,\s*\d+,\s*(\d+),/m);
  const errorMs = Math.abs(1000 * pts * num / den - mediaMs);
  assert(errorMs <= 500, 'Decoded frame outside marker tolerance');
  const staticY = motion(file, 4);
  const movingY = motion(file, 40);
  assert(movingY > staticY, 'Expected the clock to move after the static phase');
  return {errorMs, staticY, movingY};
}
