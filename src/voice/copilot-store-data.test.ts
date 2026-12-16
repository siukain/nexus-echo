import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import * as data from './copilot-store-data.js';

test('store data native cores match original including UTF16, marker objects, order and nonfinite timestamps',async()=>{
 const prior=process.env.RUST_ANYTHING_UNIT_COPILOT_STORE_DATA;process.env.RUST_ANYTHING_UNIT_COPILOT_STORE_DATA='original';
 let reference:typeof data;try{reference=await import('./copilot-store-data.js?original-store-data' as string);}finally{if(prior===undefined)delete process.env.RUST_ANYTHING_UNIT_COPILOT_STORE_DATA;else process.env.RUST_ANYTHING_UNIT_COPILOT_STORE_DATA=prior;}
 const cases:Array<[keyof typeof data,unknown[]]>=[
  ['mergeMemoryLists',[['a','b','😀','\ud800'],['b','c','\ud800']]],
  ['mergeMemoryLists',[Array.from({length:20},(_,i)=>String(i)),['0','next']]],
  ['preferredMemorySummary',['','\udfff']],
  ['archiveText',['x'.repeat(299)+'😀tail']],
  ['storedStringTail',[['x',1,null,{$utf16:[65]},'\ud800',...Array.from({length:18},(_,i)=>String(i))]]],
  ['preservedProgressKeys',[['b','a'],['a','b'],['changed','same'],['a','b'],['old','same']]],
  ['captureGapCoverage',[['yo','cliente'],[-0,NaN],[Infinity,-Infinity],['\ud800','corte']]],
  ['captureGapCoverage',[['yo'],[],[],[]]],
  ['validTranscriptEntry',['yo','hola',0]],['validTranscriptEntry',['yo','hola',NaN]],
  ['validTranscriptEntry',['yo','hola',{$num:'-0'}]],
 ];
 for(const [name,args]of cases)assert.deepEqual((data[name] as Function)(...args),(reference[name] as Function)(...args),name);
});

test('store data façade calls native and discards surplus arguments',{skip:process.env.RUST_ANYTHING_MODE==='old'||process.env.RUST_ANYTHING_UNIT_COPILOT_STORE_DATA==='original'},()=>{
 const native=createRequire(import.meta.url)('../../rust/copilot-store-data-rs/index.cjs');const original=native.archiveText;
 try{native.archiveText=()=> 'native probe';assert.equal(data.archiveText('text'),'native probe');}finally{native.archiveText=original;}
 assert.equal((data.archiveText as Function)('texto','ignored'),'texto');
 assert.deepEqual((data.mergeMemoryLists as Function)(['x'],['y'],'ignored'),['x','y']);
});
