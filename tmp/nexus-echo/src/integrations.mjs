import {createHmac} from 'node:crypto';
import {readFileSync, statSync, readdirSync, lstatSync} from 'node:fs';
import {parseEnv} from 'node:util';
import {join} from 'node:path';

const label = value => typeof value === 'string' ? value.replace(/[\x00-\x1f\x7f]+/g,' ').trim().slice(0,180) : '';
const event = (name, start) => ({name:label(name), start:label(start), kind:'event'});
const company = (name,id) => ({name:label(name),kind:'company',id});
const clean = rows => rows.filter(row => row.name).slice(0,25);

export function parseCalendar(raw) {
  if (Buffer.byteLength(raw)>2_000_000) throw Error('ICS > 2 MB');
  const lines = raw.replace(/^\uFEFF/,'').replace(/\r?\n[ \t]/g,'').split(/\r?\n/);
  const rows = [];
  let current, nested = 0;
  for (const line of lines) {
    const split = line.indexOf(':');
    if (split < 0) continue;
    const key = line.slice(0,split).split(';')[0].toUpperCase();
    const value = line.slice(split+1);
    if (key==='BEGIN' && value==='VEVENT') {current = {}; nested=0; continue;}
    if (!current) continue;
    if (key==='BEGIN') {nested++; continue;}
    if (key==='END' && nested) {nested--; continue;}
    if (nested) continue;
    if (key==='END' && value==='VEVENT') {
      if (current.STATUS !== 'CANCELLED' && current.SUMMARY && current.DTSTART) {
        const date = current.DTSTART.replace(/^(\d{4})(\d\d)(\d\d)(?:T(\d\d)(\d\d)\d\d(Z)?)?$/,
          (_,y,m,d,h,min,z)=>y+'-'+m+'-'+d+(h?' '+h+':'+min:'')+(z?' UTC':''));
        rows.push(event(current.SUMMARY,[date,current.zone].filter(Boolean).join(" ")));
      }
      current=undefined;
    } else if (['SUMMARY','DTSTART','STATUS'].includes(key)) {
      current[key]=value.replace(/\\([nN,;\\])/g,(_,c)=>/[nN]/.test(c)?' ':c);
      const zone = line.slice(0,split).match(/;TZID=([^;]+)/i)?.[1];
      if (key==='DTSTART' && zone) current.zone=label(zone);
    }
  }
  return clean(rows);
}

export async function query(provider, env, request=fetch, now=new Date()) {
  const from=now.toISOString(), until=new Date(+now+7*86400000).toISOString();
  let url, params, extract;
  switch(provider) {
    case 'google':
      url='https://www.googleapis.com/calendar/v3/calendars/primary/events';
      params={timeMin:from,timeMax:until,singleEvents:'true',orderBy:'startTime',maxResults:'25',fields:'items(summary,start,status)'};
      extract=data=>(data.items??[]).filter(e=>e.status!=='cancelled').map(e=>event(e.summary,e.start?.dateTime??e.start?.date));
      break;
    case 'outlook':
      url='https://graph.microsoft.com/v1.0/me/calendarView';
      params={startDateTime:from,endDateTime:until,$select:'subject,start,isCancelled',$top:'25',$orderby:'start/dateTime'};
      extract=data=>data.value.filter(e=>!e.isCancelled).map(e=>event(e.subject,[e.start?.dateTime,e.start?.timeZone].join(' ')));
      break;
    case 'hubspot':
      url='https://api.hubapi.com/crm/v3/objects/companies';
      params={limit:'25',properties:'name',archived:'false'};
      extract=data=>data.results.map(c=>company(c.properties?.name,c.id));
      break;
    case 'salesforce': {
      const host=env.NEXUS_SALESFORCE_HOST;
      if (!/^[a-z0-9-]+(?:\.sandbox)?\.my\.salesforce\.com$/i.test(host)) throw Error('NEXUS_SALESFORCE_HOST');
      url='https://'+host+'/services/data/v62.0/query';
      params={q:'SELECT Id,Name FROM Account ORDER BY LastModifiedDate DESC LIMIT 25'};
      extract=data=>data.records.map(c=>company(c.Name,c.Id));
      break;
    }
    default: throw Error('invalid provider');
  }
  const key='NEXUS_'+provider.toUpperCase()+'_TOKEN';
  const token=env[key]?.trim();
  if (!token) throw Error(key+' · .env.integrations');
  const endpoint=new URL(url);
  endpoint.search=new URLSearchParams(params);
  try {
    const response=await request(endpoint,{method:'GET',redirect:'error',signal:AbortSignal.timeout(10000),
      headers:{Authorization:'Bearer '+token,Accept:'application/json'}});
    if (!response.ok) return {error:'HTTP '+response.status};
    const rows=clean(extract(await response.json()));
    for(const row of rows) if(row.kind==='company' && row.id) row.proof=proof(provider,row,env);
    return {rows};
  } catch (e) { return {error:['AbortError','TimeoutError'].includes(e?.name)?'Timeout':'Unavailable'}; }
}

export async function loadSource(input) {
  if (input.publish === true) return {error:'CRM publication disabled'};
  if (input.provider==='history') {
    const root=join(input.profile,'recordings');
    let entries;
    try { entries=readdirSync(root,{withFileTypes:true}); }
    catch(e) { if (e.code==='ENOENT') return {rows:[]}; throw e; }
    const names=entries.filter(e=>e.isDirectory() && /^\d{20}-\d{3}$/.test(e.name)).map(e=>e.name).sort().reverse();
    const rows=[];
    const date=new Intl.DateTimeFormat(undefined,{dateStyle:'medium',timeStyle:'medium'});
    for(const id of names) {
      const ms=Number(id.slice(0,20));
      if(!Number.isSafeInteger(ms) || ms>8.64e15) continue;
      const dir=join(root,id);
      const regular=file=>lstatSync(join(dir,file),{throwIfNoEntry:false})?.isFile();
      const partial=!!regular('openscreen.partial.mp4');
      if (!partial && !regular('manifest.json')) continue;
      rows.push({id,partial,name:date.format(ms)});
      if (rows.length===50) break;
    }
    return {rows};
  }
  if (input.provider==='ics') {
    const stat=statSync(input.file);
    if (!stat.isFile() || stat.size>2_000_000) throw Error('ICS · 2 MB');
    return {rows:parseCalendar(readFileSync(input.file,'utf8'))};
  }
  const path=join(input.profile,'.env.integrations');
  let env={};
  try {
    const stat=statSync(path);
    if (!stat.isFile() || stat.size>65536 || (process.platform!=='win32' && (stat.mode & 0o077))) throw Error();
    env=parseEnv(readFileSync(path,'utf8'));
  } catch (e) { if (e.code!=='ENOENT') throw Error('.env.integrations · 0600'); }
  try { return await query(input.provider,env); }
  catch { return {error:'Configuration'}; }
}

// Local dashboard sorting only. Preserve the provider's original label in the agenda.
export function calendarTime(start) {
  const match = /^(\d{4}-\d\d-\d\d)(?:[T ](\d\d:\d\d)(?::(\d\d)(?:\.\d+)?)?)?(?: ?(Z|[+-]\d\d:\d\d|[A-Za-z_]+(?:\/[A-Za-z_+-]+)*))?$/.exec(start);
  if (!match) return null;
  const [,day,hm,seconds,zone] = match;
  const iso = day+'T'+(hm || '23:59')+':'+(seconds || '00');
  if (!zone || zone==='Z' || /^[+-]/.test(zone)) return Date.parse(iso+(zone||'')) || null;
  try {
    const clock = new Intl.DateTimeFormat('sv-SE',{timeZone:zone,dateStyle:'short',timeStyle:'medium',hourCycle:'h23'});
    const wall = Date.parse(iso+'Z');
    let guess = wall;
    for(let i=0;i<2;i++) guess+=wall-Date.parse(clock.format(guess).replace(' ','T')+'Z');
    return Number.isFinite(guess) ? guess : null;
  } catch { return null; }
}

// Bind the selected company to the credentials used for lookup, even if the profile changes.
function proof(provider,row,env) {
  return createHmac('sha256',env['NEXUS_'+provider.toUpperCase()+'_TOKEN'].trim())
    .update(JSON.stringify([provider,env.NEXUS_SALESFORCE_HOST,row.id,row.name])).digest('hex');
}

export async function publishNote({provider,target,body,approved},env,request=fetch) {
  const hub=provider==='hubspot', host=env.NEXUS_SALESFORCE_HOST;
  if(approved!==true || typeof body!=='string' || !body.trim() || body.length>16000 ||
     typeof target?.id!=='string' || !target.name ||
     !(hub ? /^[0-9]{1,24}$/.test(target.id) : provider==='salesforce' &&
       /^001[a-zA-Z0-9]{12}(?:[a-zA-Z0-9]{3})?$/.test(target.id) &&
       /^[a-z0-9-]+(?:\.sandbox)?\.my\.salesforce\.com$/i.test(host))) return {error:'Invalid selection'};
  const token=env['NEXUS_'+provider.toUpperCase()+'_TOKEN']?.trim();
  if(!token || target.proof!==proof(provider,target,env)) return {error:'Account changed'};
  const headers={Authorization:'Bearer '+token,Accept:'application/json','Content-Type':'application/json'};
  const options=()=>({headers,redirect:'error',signal:AbortSignal.timeout(12000)});
  try {
    let url, payload;
    if(hub) {
      const root='https://api.hubapi.com/crm/';
      const labels=await request(root+'v4/associations/notes/companies/labels',{...options(),method:'GET'});
      if(!labels.ok) return {error:'HTTP '+labels.status};
      const type=(await labels.json()).results.find(t=>t.category==='HUBSPOT_DEFINED' && t.label===null);
      if(!Number.isSafeInteger(type?.typeId)) return {error:'Association'};
      url=root+'v3/objects/notes';
      const html=body.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('\n','<br>');
      payload={properties:{hs_timestamp:new Date().toISOString(),hs_note_body:html},
        associations:[{to:{id:target.id},types:[{associationCategory:type.category,associationTypeId:type.typeId}]}]};
    } else {
      url='https://'+host+'/services/data/v62.0/sobjects/Note';
      payload={ParentId:target.id,Title:'Nexus Echo',Body:body};
    }
    const response=await request(url,{...options(),method:'POST',body:JSON.stringify(payload)});
    if(!response.ok) return {error:'HTTP '+response.status};
    const {id}=await response.json();
    return typeof id==='string' && id ? {id} : {error:'Unknown result'};
  } catch { return {error:'Unknown result'}; }
}
