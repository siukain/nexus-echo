import {test} from 'node:test';
import assert from 'node:assert/strict';
import {identityEvidenceFailure,requiredEvidenceMissing,citationMatches,resultEvidenceMissing} from './meeting-review-evidence.js';
test('evidence predicates preserve duplicate, objective, requirement and result decisions',()=>{
  assert.equal(identityEvidenceFailure(['O'],['s'],['O']),null);
  assert.equal(identityEvidenceFailure(['O','O'],['s'],['other']),'IDs duplicados');
  assert.equal(identityEvidenceFailure(['O'],['s'],['other']),'Objetivos del informe no coinciden con la pauta');
  assert.equal(requiredEvidenceMissing([0],[true]),true);
  assert.equal(requiredEvidenceMissing([0],[false]),false);
  assert.equal(resultEvidenceMissing(['cumplido'],[0]),true);
  assert.equal(resultEvidenceMissing(['no_evaluable'],[0]),false);
});
test('citations preserve UTF16 inclusion, speaker and optional strict timestamps',()=>{
  assert.equal(citationMatches('Texto 😀','Cliente',42,'\ud83d','Cliente',42),true);
  assert.equal(citationMatches('Texto','Cliente',undefined,'Texto','Cliente',undefined),true);
  assert.equal(citationMatches('Texto','Cliente',undefined,'Texto','Cliente',42),false);
  assert.equal(citationMatches('Texto','Cliente',NaN,'Texto','Cliente',NaN),false);
  assert.equal(citationMatches('Texto','Cliente',-0,'Texto','Cliente',0),true);
  assert.equal(citationMatches('Texto','Cliente',42,'inventado','Cliente',42),false);
  assert.equal(citationMatches('Texto','Cliente',42,'Texto','Vendedor',42),false);
});
