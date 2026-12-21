// Synthetic helper for the Rust protocol tests. No devices or network.
import assert from 'node:assert/strict';
import {appendFileSync, copyFileSync, existsSync, readFileSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {createInterface} from 'node:readline';

const directory = process.argv[2];
const fixture = process.env.COPILOT_MACOS_BRIDGE_FIXTURE;
const scenario = process.env.COPILOT_MACOS_BRIDGE_CASE;
const emit = (event, fields = {}) => console.log(JSON.stringify({version:1,event,...fields}));
let pending, next = 0;
function segment(final) {
  assert.equal(pending, undefined);
  pending = 'helper-01234567-89ab-4cde-8f01-23456789abcd-' + next + '.mp4.tmp';
  const target = join(directory, pending);
  if (final && scenario === 'corrupt') writeFileSync(target, 'invalid MP4');
  else copyFileSync(join(fixture, final ? 'last.mp4' : 'first.mp4'), target);
  emit('segment_ready', {file:pending, origin_epoch_ms:1700000000000, start_ms:2000*next, end_ms:final ? 3000 : 2000});
}
writeFileSync(join(fixture,'pid.txt'),String(process.pid));
emit('ready');
for await (const line of createInterface({input:process.stdin})) {
  const {version, command, file, localWhisper} = JSON.parse(line);
  assert.equal(version,1);
  switch (command) {
    case 'select':
      if (scenario !== 'stop_picker') emit(scenario === 'cancel' ? 'selection_cancelled' : 'selected');
      break;
    case 'start':
      emit('recording');
      emit('levels',{mic:{peak:1234,quiet:0},usage:{cpu:12,peakMiB:53}});
      assert.equal(localWhisper,scenario==='success');
      if (localWhisper) emit('local_pcm',{speaker:'cliente',chunkStartMs:1700000000000,durationMs:6000,audio:'A'.repeat(768060)});
      segment(false);
      break;
    case 'stop':
      if (scenario === 'stop_picker') emit('stopped');
      else segment(true);
      break;
    case 'segment_ack': {
      assert.ok(pending);
      assert.equal(file,pending);
      assert.ok(!existsSync(join(directory,file)));
      const {segments} = JSON.parse(readFileSync(join(directory,'manifest.json'),'utf8'));
      const anchor = JSON.parse(readFileSync(join(directory,'anchor-'+String(next).padStart(8,'0')+'.json'),'utf8'));
      assert.equal(anchor.start_epoch_ms,1700000000000+next*2000);
      assert.equal(anchor.end_epoch_ms,1700000000000+(next===0?2000:3000));
      assert.equal(segments.length,next+1);
      assert.equal(segments[next].sequence,next);
      appendFileSync(join(fixture,'ack.txt'),next+'\n');
      pending = undefined;
      if (++next === 2) emit('stopped');
      break;
    }
    case 'shutdown': process.exit(0);
    default: assert.fail(command);
  }
}
