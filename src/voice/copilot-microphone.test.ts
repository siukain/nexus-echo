import {test} from 'node:test';import assert from 'node:assert/strict';import {runInNewContext} from 'node:vm';import {microphoneScript} from './copilot-microphone-ui.js';
test('chosen microphone uses exact device, persists choice and test releases its tracks',async()=>{
 const nodes=new Map<string,any>();const $=(id:string)=>{if(!nodes.has(id))nodes.set(id,{value:'',append(){},replaceChildren(){},textContent:'',disabled:false});return nodes.get(id);};let stored='usb-mic',constraints:any,stops=0,tick:any;let time=10000;const window:any={addEventListener(){},copilotCapture:{status:()=>({microphone:false})}};
 class Context{async resume(){}async close(){}createAnalyser(){return{fftSize:256,getFloatTimeDomainData(a:any){a.fill(.1);}};}createMediaStreamSource(){return{connect(){}};}}
 runInNewContext(microphoneScript,{$,window,localStorage:{getItem:()=>stored,setItem:(_:string,v:string)=>stored=v},navigator:{mediaDevices:{enumerateDevices:async()=>[{kind:'audioinput',deviceId:'usb-mic',label:'USB microphone'}],getUserMedia:async(c:any)=>{constraints=c;return{getAudioTracks:()=>[{label:'USB microphone'}],getTracks:()=>[{stop(){stops++;}}]};},addEventListener(){}}},document:{createElement:()=>({})},AudioContext:Context,Float32Array,Math,Date:{now:()=>time},setInterval:(f:any)=>{tick=f;},clearInterval(){}});
 assert.equal(window.copilotMicrophone.constraints().deviceId.exact,'usb-mic');await window.copilotMicrophone.test();assert.equal(constraints.audio.deviceId.exact,'usb-mic');time+=8100;tick();assert.equal(stops,1);assert.ok($('cw-mic-status').textContent.includes('Se detectó audio'));
 $('cw-mic-select').value='other';$('cw-mic-select').onchange();assert.equal(stored,'other');assert.equal(window.copilotMicrophone.constraints().deviceId.exact,'other');window.copilotMicrophone.active({label:'USB microphone'});assert.equal($('cw-mic-select').disabled,true);window.copilotMicrophone.idle();assert.equal($('cw-mic-select').disabled,false);
});

test('late permission result is released after microphone test cancellation',async()=>{
 const nodes=new Map<string,any>();const $=(id:string)=>{if(!nodes.has(id))nodes.set(id,{append(){},replaceChildren(){},value:'',textContent:''});return nodes.get(id);};
 let complete:(value:any)=>void=()=>{},stops=0;const window:any={addEventListener(){},copilotCapture:{status:()=>({microphone:false})}};
 runInNewContext(microphoneScript,{$,window,localStorage:{getItem:()=>'',setItem(){}},navigator:{mediaDevices:{enumerateDevices:async()=>[],getUserMedia:()=>new Promise(r=>complete=r)}},document:{createElement:()=>({})},clearInterval(){}});
 const pending=window.copilotMicrophone.test();window.copilotMicrophone.stopPreview();complete({getTracks:()=>[{stop(){stops++;}}]});await pending;assert.equal(stops,1);assert.equal($('cw-mic-test').disabled,false);
});
