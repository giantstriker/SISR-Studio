// Exercise the exact CEF registration adapter in a private JS context.
import {readFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
import test from 'node:test';
import assert from 'node:assert/strict';

const source = readFileSync(new URL('../../src/shortcut/registration/online.js',import.meta.url),'utf8');
const app = 0xf1234567;
const folder = 'C:\\应用 & 工作室\\张三';
const exe = folder + '\\SISR Studio.exe';
const options = '--engine --studio-relay';

function sandbox(update=false) {
    const writes=[];
    const name = update?'SteamInput Studio':'SISR Studio';
    const apps = new Map();
    const row = {appid:app,display_name:name,BIsShortcut:()=>true};
    const previous = update?{id:app,exe:'"D:\\Old\\SteamInputStudio.exe"',args:'',folder:'D:\\Old'}:null;
    const details = {unAppID:app,strShortcutExe:previous?.exe ?? exe,strLaunchOptions:'',
        strShortcutStartDir:previous?.folder ?? ''};
    if(update) apps.set(app,row);
    let owner=2166136261;
    for(const c of 'tester') owner=Math.imul(owner^c.charCodeAt(0),16777619);
    const req={name,aliases:['SISR Studio','SteamInput Studio','SISRStudio'],exe,folder,owner:owner>>>0,previous,ids:update?[app]:[]};
    let closed=0;
    const api = {
        AddShortcut(title,path,dir,args){
            writes.push(['add',title,path,dir,args]);
            Object.assign(details,{strShortcutExe:path,strShortcutStartDir:dir,strLaunchOptions:args});
            apps.set(app,row);
            return app;
        },
        RegisterForAppDetails(id,fn){assert.equal(id,app);fn(details);return {unregister(){closed++;}};},
        SetShortcutExe(id,value){assert.equal(id,app);writes.push(['exe',value]);details.strShortcutExe=value;},
        SetShortcutStartDir(id,value){assert.equal(id,app);writes.push(['dir',value]);details.strShortcutStartDir=value;},
        SetShortcutLaunchOptions(id,value){assert.equal(id,app);writes.push(['args',value]);details.strLaunchOptions=value;},
    };
    const window={appStore:{m_bIsInitialized:true,m_mapApps:apps},
        loginStore:{accountName:'Tester'},SteamClient:{Apps:api}};
    const bridge=runInNewContext('('+source+')',{window,setTimeout:fn=>fn()});
    return {window,req,row,apps,details,api,writes,closed:()=>closed,run:()=>bridge(req)};
}

test('Steam shortcut is created once with the ID assigned by the client',async()=>{
    const c=sandbox();
    const r=await c.run();
    assert.equal(r.ok,true);
    assert.equal(r.app,app);
    assert.deepEqual(c.writes,[['add','SISR Studio',exe,'',''],
        ['exe','"'+exe+'"'],['dir',folder+'\\'],['args',options]]);
    assert.equal((await c.run()).skipped,true);
    assert.equal(c.writes.length,4);
    assert.equal(c.closed(),1);
});
test('Existing shortcut keeps its original name and ID across a move',async()=>{
    const c=sandbox(true);
    const r=await c.run();
    assert.equal(r.ok,true);
    assert.equal(r.app,app);
    assert.deepEqual(c.writes,[['exe','"'+exe+'"'],['dir',folder+'\\'],['args',options]]);
    assert.equal(c.row.display_name,'SteamInput Studio');
    assert.equal(c.closed(),1);
});
test('No Steam calls if the client is unavailable, loading, switched users or edited independently',async()=>{
    for (const edit of [
        c=>c.window.loginStore.accountName='different',
        c=>c.window.appStore.m_bIsInitialized=false,
        c=>c.window.appStore.m_mapApps.clear(),
        c=>delete c.api.SetShortcutStartDir,
        c=>delete c.api.RegisterForAppDetails,
        c=>c.row.display_name='Another game',
        c=>c.row.BIsShortcut=()=>false,
        c=>c.details.strShortcutExe='Important.exe',
        c=>c.details.strLaunchOptions='--my-options',
        c=>c.details.strShortcutStartDir='D:\\New folder',
        c=>c.details.unAppID++,
        c=>c.req.exe='C:\\Other.exe',
        c=>c.req.folder='C:\\Other folder',
        c=>delete c.window.SteamClient,
    ]) {
        const c=sandbox(true);
        edit(c);
        assert.equal((await c.run()).skipped,true,edit.toString());
        assert.deepEqual(c.writes,[]);
    }
});
test('An interrupted or ambiguous client add cannot write fields on another shortcut',async()=>{
    for (const returnId of [undefined,null,12,'1234',0x100000000,0xf1000000]) {
        const c=sandbox();
        c.api.AddShortcut=()=>{c.writes.push(['add']);return returnId;};
        assert.equal((await c.run()).ok,false);
        assert.deepEqual(c.writes,[['add']]);
    }
    const c=sandbox();
    c.api.AddShortcut=()=>{c.writes.push(['add']);c.window.loginStore.accountName='other';return app;};
    assert.equal((await c.run()).ok,false);
    assert.deepEqual(c.writes,[['add']]);
});
test('A changed account during an asynchronous write stops the remaining updates and unsubscribes',async()=>{
    const c=sandbox(true);
    c.api.SetShortcutExe=async()=>{c.writes.push(['exe']);c.window.loginStore.accountName='other';};
    assert.equal((await c.run()).ok,false);
    assert.deepEqual(c.writes,[['exe']]);
    assert.equal(c.closed(),1);
});

test('Renamed in-memory games and legacy aliases cannot cause a duplicate add',async()=>{
    for(const title of ['SISR Studio','sisrStudio','SteamInput Studio']) {
        const c=sandbox();
        c.req.ids.push(0xf0000001);
        c.apps.set(0xf0000001,{...c.row,appid:0xf0000001,display_name:title});
        assert.equal((await c.run()).skipped,true);
        assert.deepEqual(c.writes,[]);
    }
});
test('Changes to launch fields while awaiting a client operation win',async()=>{
    for (const field of ['strShortcutStartDir','strShortcutExe','strLaunchOptions']){
        const c=sandbox(true);
        c.api.SetShortcutExe=async()=>{c.writes.push(['exe']);c.details[field]='C:\\UserChoice';};
        assert.equal((await c.run()).ok,false);
        assert.deepEqual(c.writes,[['exe']]);
        assert.equal(c.details[field],'C:\\UserChoice');
        assert.equal(c.closed(),1);
    }
});
test('Optional AddShortcut fields are initialized by named methods even when positions differ',async()=>{
    const c=sandbox();
    c.api.AddShortcut=(name,path,args,cmdline)=>{
        assert.equal(args,'');
        assert.equal(cmdline,'');
        c.details.strShortcutExe=path;
        c.apps.set(app,c.row);
        return app;
    };
    assert.equal((await c.run()).ok,true);
    assert.equal(c.details.strLaunchOptions,options);
    assert.equal(c.details.strShortcutStartDir,folder+'\\');
});
test('A user-defined start directory observed immediately after adding is retained',async()=>{
    const c=sandbox();
    c.api.AddShortcut=()=>{c.apps.set(app,c.row);c.details.strShortcutStartDir='D:\\ThirdParty';return app;};
    assert.equal((await c.run()).ok,false);
    assert.equal(c.details.strShortcutStartDir,'D:\\ThirdParty');
    assert.deepEqual(c.writes,[]);
});
