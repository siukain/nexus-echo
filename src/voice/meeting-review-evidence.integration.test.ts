import {test} from 'node:test';
import assert from 'node:assert/strict';
import {z} from 'zod';
import {validateReport} from './meeting-review.js';
const agenda={client:'Cliente',purpose:'tecnica' as const,context:'',objectives:[{id:'O',text:'Confirmar',priority:1}]};
const segments=[{id:'s',speaker:'Cliente',text:'Texto 😀 confirmado',origin:'captura',ts:42}];
const report=()=>({summary:'',coverage:'',objectiveResults:[{objectiveId:'O',status:'cumplido',rationale:'',evidence:[{segmentId:'s',quote:'Texto',speaker:'Cliente',timestamp:42}],uncertainties:[],nextQuestion:''}],strengths:[] as {observation:string,evidence:{segmentId:string,quote:string,speaker:string,timestamp:number}[]}[],improvements:[],commitments:[],unknowns:[],spokenSummary:''});
const verify=(value:ReturnType<typeof report>)=>validateReport(JSON.stringify(value),agenda,segments);
test('public report validation preserves the first factual failure in original order',()=>{
  const duplicate=report();duplicate.objectiveResults[0].objectiveId='other';duplicate.strengths=[{observation:'x',evidence:[]}];
  assert.throws(()=>validateReport(JSON.stringify(duplicate),{...agenda,objectives:[...agenda.objectives,...agenda.objectives]},segments),{name:'Error',message:'IDs duplicados'});
  assert.throws(()=>verify(duplicate),{name:'Error',message:'Objetivos del informe no coinciden con la pauta'});
  const assertion=report();assertion.strengths=[{observation:'x',evidence:[]}];assertion.objectiveResults[0].evidence[0].quote='inventada';
  assert.throws(()=>verify(assertion),{name:'Error',message:'Afirmación sin evidencia'});
  const quote=report();quote.objectiveResults[0].evidence=[];quote.strengths=[{observation:'x',evidence:[{segmentId:'s',quote:'inventada',speaker:'Cliente',timestamp:42}]}];
  assert.throws(()=>verify(quote),{name:'Error',message:'Evidencia no coincide con la transcripción'});
  quote.strengths[0].evidence[0].quote='Texto';
  assert.throws(()=>verify(quote),{name:'Error',message:'Resultado sin evidencia'});
});
test('public report parsing and UTF16 quotes preserve existing boundaries',()=>{
  const value=report();value.objectiveResults[0].evidence[0].quote='\ud83d';assert.equal(verify(value).objectiveResults[0].evidence[0].quote,'\ud83d');
  assert.throws(()=>validateReport('{',agenda,segments),SyntaxError);
  const invalid=report();(invalid.objectiveResults[0].evidence[0] as any).timestamp=null;
  assert.throws(()=>verify(invalid),error=>error instanceof z.ZodError);
});
