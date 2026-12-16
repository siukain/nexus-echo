import {test} from 'node:test';
import assert from 'node:assert/strict';
import {reviewIsStale,cachedReviewIndex,spokenReviewIndex} from './meeting-review-policy.js';
test('staleness keeps strict JavaScript number equality semantics',()=>{
  assert.equal(reviewIsStale(1,2,1,2),false);
  assert.equal(reviewIsStale(1,2,2,2),true);
  assert.equal(reviewIsStale(1,2,1,3),true);
  assert.equal(reviewIsStale(-0,Infinity,0,Infinity),false);
  assert.equal(reviewIsStale(NaN,2,NaN,2),true);
});
test('cache chooses first active or completed fingerprint, never a failed or cancelled review',()=>{
  assert.equal(cachedReviewIndex(['x','x','x'],['failed','running','completed'],'x'),1);
  assert.equal(cachedReviewIndex(['x','x'],['queued','completed'],'x'),0);
  assert.equal(cachedReviewIndex(['x'],['completed'],'y'),-1);
  assert.equal(cachedReviewIndex(['x'],[],'x'),-1);
});
test('spoken summary selects most recent completed nonstale review',()=>{
  assert.equal(spokenReviewIndex(['completed','completed','running','completed'],[false,false,false,true]),1);
  assert.equal(spokenReviewIndex(['completed','failed'],[]),0);
  assert.equal(spokenReviewIndex([],[]),-1);
  assert.equal(spokenReviewIndex(['completed'],[true]),-1);
});
