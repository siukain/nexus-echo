import {test} from 'node:test';
import assert from 'node:assert/strict';
import {openAIParameters,openAIErrorMessage} from './copilot-openai-protocol.js';

test('native OpenAI policy preserves model-prefix effort defaults and token ceilings',()=>{
 const fast=openAIParameters('gpt-6.1-terra','gpt-5-deep','pauta','instrucciones','invalid',false);
 assert.deepEqual(fast,{model:'gpt-6.1-terra',instructions:'instrucciones',reasoning:{effort:'none'},input:'pauta',store:false,max_output_tokens:650});
 const deep=openAIParameters('gpt-6.1-terra','gpt-5-deep','pauta','instrucciones','invalid',true);
 assert.equal(deep.reasoning?.effort,'low');assert.equal(deep.max_output_tokens,6000);assert.equal(deep.model,'gpt-5-deep');
 const other=openAIParameters('GPT-6','other','pauta','instrucciones','high',false);
 assert.equal('reasoning' in other,false);assert.equal(other.store,false);
});

test('native OpenAI policy retains UTF16 data and only exposes sanitized status messages',()=>{
 const value=openAIParameters('gpt-6','deep',' \ud800😀 ','\ufeffinstructions','none',false);
 assert.equal(value.input,' \ud800😀 ');assert.equal(value.instructions,'\ufeffinstructions');
 assert.equal(openAIErrorMessage(401),'OpenAI API: clave inválida.');
 assert.equal(openAIErrorMessage(429),'OpenAI API: límite o saldo insuficiente.');
 assert.equal(openAIErrorMessage(undefined),openAIErrorMessage(Number.NaN));
 assert.equal(openAIErrorMessage(500),'OpenAI API no completó la respuesta. No se cambió de proveedor.');
});
