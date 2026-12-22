/** Read only the native setting schema. Never export bindings, URLs or current values. */
import { writeFileSync } from 'node:fs';
const pages = await (await fetch('http://127.0.0.1:8080/json/list',{redirect:'error'})).json();
const page = pages.find(p=>p.title==='SharedJSContext');
if(!page || !/^[a-zA-Z0-9-]+$/.test(page.id)) throw Error('Steam editor unavailable');
const ws = new WebSocket('ws://127.0.0.1:8080/devtools/page/'+page.id);
const timer=setTimeout(()=>{ws.close();process.exitCode=1},8000);
const expression = `Array.from(window.controllerConfiguratorStore.m_mapLoadedConfigs.values()).flatMap(v=>
(v.modes??[]).filter(m=>[1,2,3,10,12].includes(m.source)).map(m=>({
source:m.source,mode:m.mode,settings:m.settings.map(s=>[s.key,s.int_min,s.int_max,s.int_default])})))`;
ws.onopen=()=>ws.send(JSON.stringify({id:1,method:'Runtime.evaluate',params:{expression,returnByValue:true}}));
ws.onmessage=({data})=>{
 const d=JSON.parse(data);
 if(d.id!==1)return;
 clearTimeout(timer);ws.close();
 const rows=d.result?.result?.value;
 if(!rows?.length)throw Error('No loaded controller settings');
 const out=rows.map(({source,mode,settings})=>{
 if(![source,mode,...settings.flat()].every(Number.isSafeInteger)||settings.some(r=>r.length!==4))throw Error('Unexpected Steam schema');
 return {source,mode,settings};
 });
 writeFileSync('verification/steam-controls/native-schema.json',JSON.stringify(out,null,2));
 console.log(out.map(m=>[m.source,m.mode,m.settings.length]));
};
