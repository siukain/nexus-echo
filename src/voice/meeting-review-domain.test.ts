import {test} from 'node:test';
import assert from 'node:assert/strict';
import {partitionSegmentIndexes} from './meeting-review-domain.js';
test('review partition retains every segment index, respecting exact limit and indivisible segments',()=>{
  assert.deepEqual(partitionSegmentIndexes([]),[[]]);
  assert.deepEqual(partitionSegmentIndexes([12000,12000,1,24001,0]),[[0,1],[2],[3],[4]]);
  assert.deepEqual(partitionSegmentIndexes([0,0,24000,0]),[[0,1,2,3]]);
  for(let n=1;n<120;n++){
    const lengths=Array.from({length:n},(_,i)=>i%7===0?30000:i*137);
    const blocks=partitionSegmentIndexes(lengths);
    assert.deepEqual(blocks.flat(),lengths.map((_,i)=>i));
    assert.ok(blocks.every(indexes=>indexes.length===1||indexes.reduce((sum,i)=>sum+lengths[i],0)<=24000));
  }
});
