import {test} from 'node:test';
import assert from 'node:assert/strict';
import {runInNewContext} from 'node:vm';
import {advicePresentationScript} from './copilot-usability-ui.js';
test('normal suggestions wait for client silence and remain until explicitly advanced',()=>{
 const nodes=new Map<string,any>();const node=(id:string)=>{if(!nodes.has(id))nodes.set(id,{append(){},textContent:'',onclick:null});return nodes.get(id);};
 let now=10000;const events:any={};const es:any={};const shown:any[]=[];let tick:any;
 runInNewContext(advicePresentationScript,{document:{createElement:()=>node('panel'),getElementById:node},window:{addEventListener:(n:string,f:any)=>events[n]=f},es,renderMessage:(e:any)=>shown.push(JSON.parse(e.data)),Date:{now:()=>now},setInterval:(f:any)=>tick=f});
 events['copilot-speaking']({detail:{channel:'cliente',speaking:true}});
 es.onmessage({data:JSON.stringify({advice:'uno',support:{focus:'uno'}})});now+=10000;tick();assert.equal(shown.length,0);
 events['copilot-speaking']({detail:{channel:'cliente',speaking:false}});now+=1600;tick();assert.equal(shown[0].advice,'uno');
 es.onmessage({data:JSON.stringify({advice:'dos',support:{focus:'dos'}})});now+=30000;tick();assert.equal(shown.length,1);
 node('advice-next').onclick();assert.equal(shown[1].advice,'dos');
});

test('snapshot is readable, duplicate clicks are coalesced and late voice cannot cross a reset',async()=>{
 const nodes=new Map<string,any>();const node=(id:string)=>{if(!nodes.has(id))nodes.set(id,{append(){},textContent:'',disabled:false});return nodes.get(id);};
 const es:any={},events:any={};let finish:(value:any)=>void=()=>{},requests=0,played=0;
 runInNewContext(advicePresentationScript,{document:{createElement:()=>node('panel'),getElementById:node},window:{addEventListener:(n:string,f:any)=>events[n]=f},es,renderMessage(){},Date:{now:()=>10000},setInterval(){},fetch:()=>{requests++;return new Promise(r=>finish=r);},playAdvice:async()=>{played++;}});
 es.onmessage({data:JSON.stringify({state:true,support:{focus:'consejo restaurado'}})});
 const pending=node('advice-read').onclick();await node('advice-read').onclick();assert.equal(requests,1);
 es.onmessage({data:JSON.stringify({reset:true})});finish({ok:true,json:async()=>({audio:'test'})});await pending;assert.equal(played,0);assert.equal(node('advice-read').disabled,false);
});
