import type {ServerResponse} from 'node:http';
import {eventRegistry,eventTargets} from './copilot-event-routing.js';

/** Rust owns numeric membership/routing. Node retains response handles and live iteration. */
export class CopilotEvents {
  private clients = new Set<ServerResponse>();
  private identities = new WeakMap<ServerResponse,number>();
  private registry: number[] = [];
  private nextIdentity = 1;
  private identity(client:ServerResponse):number {
    let id=this.identities.get(client);
    if(id===undefined){id=this.nextIdentity++;this.identities.set(client,id);}
    return id;
  }
  private update(action:'add'|'remove',client:ServerResponse):boolean {
    const id=this.identity(client),existed=this.clients.has(client);
    this.registry=eventRegistry(this.registry,action,id);
    if(this.registry.includes(id))this.clients.add(client);else this.clients.delete(client);
    return existed&&!this.clients.has(client);
  }
  add(client:ServerResponse):()=>void {
    this.update('add',client);
    return ()=>this.update('remove',client);
  }
  send(payload:Record<string,unknown>,client?:ServerResponse):void {
    const explicitId=client?this.identity(client):undefined;
    // A live Set iterator preserves adds/removes/re-adds made synchronously by write().
    for(const target of client?[client]:this.clients){
      if(!eventTargets(this.registry,explicitId).includes(this.identity(target)))continue;
      if(target.destroyed||target.writableEnded){this.update('remove',target);continue;}
      try{target.write(`data: ${JSON.stringify(payload)}\n\n`);}
      catch{this.update('remove',target);}
    }
  }
}
