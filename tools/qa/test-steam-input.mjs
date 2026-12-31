// No Steam process, external traffic, or input events. Exercise the actual bridge source.
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import assert from 'node:assert/strict';
import test from 'node:test';
import './shortcut-bridge.mjs';
import './steam-polling.mjs';

const code = readFileSync(new URL('../../src/steam_input.js', import.meta.url), 'utf8');
const choice = { stem: '中文', local:'autosave://D:/Steam/42/中文.vdf', cloud:'usercloud://42/中文' };
const device = {strSerialNumber:'Real', nControllerIndex:3, eControllerType:34};

// The target belongs to the game, while Steam must see a distinct source.
// Exercise both discovery and selection, including two of the same model.
test("Gordon wireless slot gets the physical layout, never the virtual Xbox or a second pad", async()=>{
    const sc={nControllerIndex:2,unVendorID:0x28de,unProductID:0x1102,eControllerType:2,strSerialNumber:"SC1"};
    const out={nControllerIndex:1,unVendorID:0x045e,unProductID:0x028e,eControllerType:31,strSerialNumber:"296013F"};
    const type="controller_steamcontroller_gordon";
    const {bridge,writes}=setup({editor:{EditingConfigurationAppId:0},controllerList:[out,sc],
        typeName:t=>t===2?type:"controller_xbox360",previous:{URL:"default://sisr studio",eSelectionType:1},enabled:true});
    const active=await bridge(42,null,0);
    const inspect=await bridge(42,{inspectMirror:true,protectEditor:true});
    assert.equal(inspect.gordon,true);
    assert.equal(active.gordonDefault,true);
    assert.deepEqual(active.mirrorGuard,inspect.mirrorGuard);
    const copy={...choice,physicalMirror:true,protectEditor:true,controllerType:type,mirrorGuard:inspect.mirrorGuard};
    assert.equal((await bridge(42,copy)).verified,true);
    assert.equal(writes[0][1],2);
    const mixed=setup({editor:{EditingConfigurationAppId:0},controllerList:[out,sc,device],recent:2});
    assert.equal((await mixed.bridge(42,{inspectMirror:true,protectEditor:true})).mirrorChanged,true);
    assert.equal(mixed.writes.length,0);
});

const relayModels = [
  [0x045e,0x028e,'controller_xbox360','296013F'],
  [0x054c,0x09cc,'controller_ps4','1111020BF619A500'],
  [0x057e,0x2069,'controller_switch2_pro','VIIPER-NS2PRO-01'],
  [0x054c,0x0ce6,'controller_ps5','DSA5FA9CCF9200'],
  [0x054c,0x0df2,'controller_ps5_edge','DSEA5FE9CCF9200'],
  [0x057e,0x2009,'controller_switch_pro','VIIPER-NS1PRO-01'],
];
for (const [relayModel,[unVendorID,unProductID,type]] of relayModels.entries()) {
  test('only the current relay may receive the mirror for '+type, async()=>{
    const relay={nControllerIndex:6,unVendorID,unProductID,strSerialNumber:relayModel===1?'1111C1EA054CD4A1':
      relayModel===5?'A1:D4:4C:05:EA:C1':'C1EA054CD4A1',eControllerType:34};
    const editor={EditingConfigurationAppId:0};
    const inspect={inspectMirror:true,protectEditor:true,relayModel};
    for (const [target,[vid,pid,_,serial]] of relayModels.entries()) {
      const game={nControllerIndex:8,unVendorID:vid,unProductID:pid,strSerialNumber:serial,eControllerType:34};
      const {bridge,writes,reads}=setup({editor,controllerList:[game,relay],typeName:()=>type,
        previous:{URL:'usercloud://42/active',eSelectionType:1},enabled:true});
      const discovered=await bridge(42,null,target);
      assert.equal(reads[0][1],8);
      const {mirrorGuard}=await bridge(42,inspect);
      assert.ok(mirrorGuard);
      assert.deepEqual(discovered.mirrorGuard,mirrorGuard);
      const copy={...choice,physicalMirror:true,protectEditor:true,controllerType:type,relayModel,mirrorGuard};
      assert.equal((await bridge(42,{...copy,relayModel:(relayModel+1)%6})).mirrorChanged,true);
      assert.equal(writes.length,0);
      assert.equal((await bridge(42,copy)).verified,true);
      assert.equal(writes.length,1);
      assert.equal(writes[0][1],6);
    }
    const physical={...relay,strSerialNumber:'outside'};
    const alone=setup({editor,controllerList:[physical],previous:{URL:''}});
    assert.equal((await alone.bridge(42,inspect)).mirrorChanged,true);
    assert.equal(alone.writes.length,0);
  });
}

function setup({previous, response, readback, physical = true, editor, typeName, enabled, selected=true,
                controllerList, recent, selectionType=1} = {}) {
    const writes = [];
    const reads = [];
    const controllers = controllerList ?? ['020bf619a500', '1111020BF619A500', '296013F', 'viiperns2pro', '45e-28e-9e782ab']
        .map((strSerialNumber,index)=>({strSerialNumber,nControllerIndex:index+4}));
    if (!controllerList && physical) controllers.push(device);
    const window = {
        SteamUIStore: {MostRecentlyActiveControllerIndex:recent},
        controllerConfiguratorStore: editor,
        ControllerStore: {
            GetControllers: () => controllers,
            GetControllerTypeString: typeName,
            GetControllerTypeStringByIndex: () => typeName ? 'PS4 手柄' : 'controller_ps4',
        },
        SteamClient: {Input: {
            GetConfigForAppAndController(app, pad) {
                reads.push([app,pad]);
                assert.equal(app,42);
                if (!controllerList) assert.equal(pad,3);
                if (!writes.length) {
                    if (previous instanceof Error) throw previous;
                    return typeof previous === 'function' ? previous() : previous;
                }
                return {URL:readback ? readback() : writes[0][2],bSelected:selected,bConfigurationEnabled:enabled,eSelectionType:selectionType};
            },
            SetSelectedConfigForApp(...args) { writes.push(args); return response; }
        }}
    };
    return {window, reads, writes, bridge:runInNewContext('(' + code + ')',{window, setTimeout:cb=>cb()})};
}

test('missing entry can be created for a physical controller', async () => {
    for (const previous of [null, new Error('no association')]) {
        const {writes,bridge}=setup({previous});
        const result=await bridge(42,choice);
        assert.equal(result.verified,true);
        assert.deepEqual(writes,[[42,3,choice.cloud,true,0]]);
    }
});
test('wait for the current layout, preserving selection scope', async () => {
    let n=0;
    const {bridge,writes}=setup({previous:{eSelectionType:1},readback:()=> ++n<3 ? 'default://42' : encodeURI(choice.cloud+'.vdf')});
    assert.equal((await bridge(42,choice)).verified,true);
    assert.equal(n,3);
    assert.deepEqual(writes,[[42,3,choice.cloud,true,1]]);
});
test('controller and device autosaves, including Windows path separators',async()=>{
    for(const [stem,scope] of [['real',1],['controller_ps4',0]]) {
        const local='autosave://D:/Steam/42/'+stem+'.vdf';
        const {bridge,writes}=setup({readback:()=>local.replaceAll('/','\\')});
        assert.equal((await bridge(42,{...choice,stem,local})).verified,true);
        assert.deepEqual(writes,[[42,3,local,true,scope]]);
    }
});
test('acknowledgement with the wrong game, file, or no URL is not success',async()=>{
    for (const value of ['usercloud://21/中文', 'usercloud://42/中文2',null]) {
        const {bridge}=setup({response:true,readback:()=>value});
        assert.equal((await bridge(42,choice)).applied,false);
    }
});
test('explicit rejection is reported',async()=>{
    assert.equal((await setup({response:false}).bridge(42,choice)).rejected,true);
});
test('virtual-only or read-only paths never apply a layout',async()=>{
    const missing=setup({physical:false});
    assert.equal((await missing.bridge(42,choice)).connected,false);
    assert.equal(missing.writes.length,0);
    const reader=setup({previous:{URL:choice.cloud}});
    assert.equal((await reader.bridge(42,null)).url,choice.cloud);
    assert.equal(reader.writes.length,0);
});

// The Rust bridge sends null for a game and 0/1/2 for Xbox/PS/NS output.
// Give a physical pad the same VID/PID as the target and make it most recent.
const virtualPads = [
    {unVendorID:0x045e, unProductID:0x028e, strSerialNumber:'45E-28E-9E782AB', nControllerIndex:7},
    {unVendorID:0x054c, unProductID:0x09cc, strSerialNumber:'020bf619a500', nControllerIndex:5},
    {unVendorID:0x057e, unProductID:0x2069, strSerialNumber:'VIIPERNS2PRO', nControllerIndex:9},
    {unVendorID:0x054c,unProductID:0x0ce6,strSerialNumber:'DSa5fa9ccf9200',nControllerIndex:10},
    {unVendorID:0x054c,unProductID:0x0df2,strSerialNumber:'DSEa5fe9ccf9200',nControllerIndex:11},
];
test('global reads, selection and verification stay on the requested virtual controller',async()=>{
    for (const [mode,pad] of virtualPads.entries()) {
        const physical={...pad,...device};
        const other=virtualPads[(mode+1)%3];
        const aliases=[['296013F'],['1111020BF619A500'],[],['0092cf9cfaa5'],['0092cf9cfea5']];
        for (const serial of [pad.strSerialNumber,...aliases[mode]]) {
            const target={...pad,strSerialNumber:serial};
            const {bridge,reads,writes}=setup({
                controllerList:[physical,other,target], enabled:true, recent:physical.nControllerIndex,
                previous:{URL:choice.cloud},
            });
            assert.equal((await bridge(42,null,mode)).url,choice.cloud);
            assert.deepEqual(reads,[[42,target.nControllerIndex]],'global read for '+serial);
            assert.deepEqual(writes,[]);
            const result=await bridge(42,choice,mode);
            assert.equal(result.verified,true);
            assert.equal(result.index,target.nControllerIndex);
            assert.deepEqual(writes,[[42,target.nControllerIndex,choice.cloud,true,1]],'global write for '+serial);
            assert.ok(reads.length>=3 && reads.every(([app,i])=>app===42 && i===target.nControllerIndex));
        }
    }
});
test('all PlayStation models use the shared PS layout and reject a stale PS4 URL', async () => {
    const stem = '中文__PS';
    const ps = {stem, local:`autosave://D:/Steam/42/${stem}.vdf`, cloud:`usercloud://42/${stem}`};
    for (const mode of [1, 3, 4]) {
        const pad = virtualPads[mode];
        for (const suffix of ['.vdf', '4.vdf']) {
            const {bridge,writes} = setup({
                controllerList:[pad], enabled:true, previous:{URL:choice.cloud},
                readback:()=>encodeURI(ps.cloud + suffix),
            });
            const result = await bridge(42, ps, mode);
            assert.equal(result.verified === true, suffix === '.vdf');
            assert.deepEqual(writes, [[42, pad.nControllerIndex, ps.cloud, true, 1]]);
        }
    }
});
test('global mode never falls back to a physical, mismatched, remote or ambiguous device',async()=>{
    for (const [mode,pad] of virtualPads.entries()) {
        const physical={...pad,...device};
        const label=['Studio Virtual Xbox','Studio Virtual PS4','Studio Virtual NS','Studio Virtual DualSense','Studio Virtual DualSense Edge'][mode];
        for (const [reason,candidates] of Object.entries({
            missing:[],
            wrongMode:[virtualPads[(mode+1)%3]],
            wrongVendor:[{...pad,unVendorID:0}],
            wrongProduct:[{...pad,unProductID:0}],
            remote:[{...pad,bRemoteDevice:true}],
            nameOnly:[{...pad,strName:label,strSerialNumber:'unknown'}],
            duplicate:[pad,{...pad,nControllerIndex:11}],
        })) {
            const {bridge,reads,writes}=setup({controllerList:[physical,...candidates], recent:3});
            for (const layout of [null,choice]) {
                const result=await bridge(42,layout,mode);
                assert.equal(result.connected,false,label+' '+reason);
                assert.equal(result.virtualMissing,true,label+' '+reason);
            }
            assert.deepEqual(reads,[]);
            assert.deepEqual(writes,[]);
        }
    }
});
test('replacing the virtual pad during an initial read discards the URL and prevents a write',async()=>{
    const pad=virtualPads[1];
    for (const replacement of [
        {...pad,strSerialNumber:'Real'},             // a physical pad reuses the same slot
        {...pad,strSerialNumber:'1111020BF619A500'}, // a different valid serial reuses the slot
        {...pad,nControllerIndex:11},                // the same serial moves to a new slot
    ]) {
        for (const layout of [null,choice]) {
            const controllerList=[device,pad];
            const {bridge,reads,writes}=setup({controllerList,previous:async()=>{
                await Promise.resolve();
                controllerList[1]=replacement;
                return {URL:choice.cloud};
            }});
            const result=await bridge(42,layout,1);
            assert.equal(result.virtualMissing,true);
            assert.equal(result.connected,false);
            assert.equal(result.url,undefined);
            assert.deepEqual(reads,[[42,pad.nControllerIndex]]);
            assert.deepEqual(writes,[]);
        }
    }
});
test('a matching URL from a reused virtual slot cannot confirm the earlier write',async()=>{
    const pad=virtualPads[2];
    const controllerList=[device,pad];
    const {bridge,reads,writes}=setup({controllerList,readback:()=>{
        controllerList[1]={...pad,strSerialNumber:'Real'};
        return choice.cloud;
    }});
    const result=await bridge(42,choice,2);
    assert.equal(result.virtualMissing,true);
    assert.notEqual(result.verified,true);
    assert.notEqual(result.applied,true);
    assert.deepEqual(writes,[[42,pad.nControllerIndex,choice.cloud,true,1]]);
    assert.deepEqual(reads,[[42,pad.nControllerIndex],[42,pad.nControllerIndex]]);
});
test('game mode with explicit null target ignores a recently active virtual pad',async()=>{
    const {bridge,reads,writes}=setup({controllerList:[...virtualPads,device],recent:7});
    assert.equal((await bridge(42,choice,null)).verified,true);
    assert.deepEqual(writes,[[42,device.nControllerIndex,choice.cloud,true,0]]);
    assert.ok(reads.length>=2 && reads.every(([,i])=>i===device.nControllerIndex));
});
test('localized controller labels do not turn native autosaves into cloud layouts',async()=>{
    const typeName = type => {
        assert.equal(type,34);
        return 'controller_ps4';
    };
    const {bridge,writes}=setup({typeName,previous:{eSelectionType:1}});
    const local='autosave://D:/Steam/42/controller_ps4.vdf';
    assert.equal((await bridge(42,{...choice,stem:'controller_ps4',local})).verified,true);
    assert.deepEqual(writes,[[42,3,local,true,0]]);
});

function editing(props={}) {
    return {
        EditingConfigurationAppId:42,
        EditingConfigurationControllerIndex:3,
        ClearSelectedConfigCache() { assert.fail('must not stop all controllers'); },
        ReloadEditingConfiguration() { assert.fail('unexpected reload'); },
        ...props,
    };
}
const behaviors={...choice,modes:[[0,3,7,false],[0,3,1,true],[4,11,4,false]]};
test('an open Steam layout is read-only even between saves and across controller indices',async()=>{
    for(const index of [2,3]){
        const editor=editing({EditingConfigurationControllerIndex:index,m_nEditNumber:2,m_nLastSavedEditNumber:2});
        const {bridge,writes,window}=setup({editor,previous:{URL:choice.cloud}});
        const input=window.SteamClient.Input;
        input.StopEditingControllerConfiguration=()=>assert.fail("must not close editor");
        input.ClearSelectedConfigForApp=()=>assert.fail("must not clear selection");
        assert.equal((await bridge(42,null)).editorBusy,true);
        assert.equal((await bridge(42,behaviors)).editorBusy,true);
        assert.equal(writes.length,0);
        editor.EditingConfigurationAppId=1;
        assert.equal((await bridge(42,behaviors)).verified,true);
    }
});
test('editor opening at cache invalidation never strands the prior selection',async()=>{
    for (const physicalMirror of [true,false]) {
        const editor=editing({EditingConfigurationAppId:0});
        const {bridge,writes,window}=setup({editor});
        let selected='old';
        editor.m_mapCurrentSelectedConfigs=new Map([[3,{delete(){editor.EditingConfigurationAppId=42;}}]]);
        window.SteamClient.Input.ClearSelectedConfigForApp=()=>{selected=null;};
        assert.equal((await bridge(42,{...choice,physicalMirror})).editorBusy,true);
        assert.equal(writes.length,0);
        assert.equal(selected,'old');
    }
});
test('replace the active selection without clearing either scope on rejection',async()=>{
    for (const eSelectionType of [0,1]) for (const physicalMirror of [false,true]) {
        let selected='old';
        const {bridge,writes,window}=setup({response:false,previous:{eSelectionType}});
        window.SteamClient.Input.ClearSelectedConfigForApp=()=>{selected=null;};
        assert.equal((await bridge(42,{...choice,physicalMirror})).rejected,true);
        assert.deepEqual(writes,[[42,3,choice.cloud,true,eSelectionType]]);
        assert.equal(selected,'old');
    }
});
test('stop on a slot that becomes remote, ambiguous or changes device generation',async()=>{
    const pad=virtualPads[1];
    for (const mutate of [
        pads=>{pads[0]={...pad,bRemoteDevice:true};},
        pads=>{pads[0]={...pad,strSerialNumber:"020bf619a501"};},
        pads=>{pads.push({...pad,nControllerIndex:pad.nControllerIndex+1});},
    ]) {
        const pads=[pad];
        const {bridge,writes}=setup({enabled:true,controllerList:pads,previous(){mutate(pads);}});
        assert.equal((await bridge(42,choice,1)).virtualMissing,true);
        assert.equal(writes.length,0);
    }
});
test('busy editors, previews and unsaved changes are preserved',async()=>{
    for(const props of [{BIsPreviewing:true},{IsUpdatingEditingConfiguration:true},
        {m_nEditNumber:2,m_nLastSavedEditNumber:1}]){
        const {bridge,writes}=setup({editor:editing(props)});
        assert.equal((await bridge(42,choice)).editorBusy,true);
        assert.equal(writes.length,0);
    }
});
test('disabled Steam Input and open editors are reported',async()=>{
    assert.equal((await setup({enabled:false}).bridge(42,choice)).disabled,true);
    for(const props of [{BEditingConfigurationLoadFailed:true,ReloadEditingConfiguration(){}},
        {ReloadEditingConfiguration(){throw Error('editor unavailable');}}]){
        assert.equal((await setup({editor:editing(props)}).bridge(42,choice)).editorBusy,true);
    }
});

// Keep the per-game preference independent of the selected layout. The setter
// can acknowledge a request before the details store observes the new value.
function setupGameInput(prior, {confirmAfter=1, ...options}={}) {
    const mock=setup(options);
    const state={eEnableThirdPartyControllerConfiguration:prior};
    const settings=[], lookups=[];
    let pending;
    mock.window.appDetailsStore={
        GetAppDetails(app) {
            lookups.push(app);
            if (pending && pending.app===app && ++pending.polls>=confirmAfter) {
                state.eEnableThirdPartyControllerConfiguration=pending.value;
                pending=undefined;
            }
            return state;
        }
    };
    mock.window.SteamClient.Apps={
        SetThirdPartyControllerConfiguration(app,value) {
            settings.push([app,value]);
            pending={app,value,polls:0};
            return true;
        }
    };
    return {...mock,state,settings,lookups};
}

test('per-app override needs no connected pad or active editor and verifies each write',async()=>{
    for (const prior of [0,1,2]) {
        const {bridge,window}=setup();
        delete window.ControllerStore;
        delete window.SteamClient.Input;
        const cached=new Map([[42,'old'],[66,'untouched']]);
        window.controllerConfiguratorStore={m_mapCurrentSelectedConfigs:new Map([[1,cached]])};
        const writes=[];
        let notify,closed=0;
        window.SteamClient.Apps={
            RegisterForAppDetails(app,callback) {
                assert.equal(app,42);
                notify=callback;
                callback({unAppID:42,eEnableThirdPartyControllerConfiguration:prior});
                return {unregister(){closed++;}};
            },
            SetThirdPartyControllerConfiguration(app,value) {
                writes.push([app,value]);
                notify({unAppID:app,eEnableThirdPartyControllerConfiguration:value});
            }
        };
        const read=await bridge(42,{gameOverride:'read'});
        assert.deepEqual([read.ok,read.app,read.value],[true,42,prior]);
        const mismatch=await bridge(42,{gameOverride:'set',expected:(prior+1)%3,value:prior});
        assert.equal(mismatch.changed,true);
        assert.equal((await bridge(42,{gameOverride:'set',expected:prior,value:prior})).ok,true);
        assert.deepEqual(writes,[]);
        assert.equal(cached.has(42),true);
        const value=(prior+1)%3;
        const write=await bridge(42,{gameOverride:'set',expected:prior,value});
        assert.deepEqual([write.ok,write.app,write.prior,write.value],[true,42,prior,value]);
        assert.deepEqual(writes,[[42,value]]);
        assert.deepEqual([...cached],[[66,'untouched']]);
        assert.equal(closed,4);
    }
});

test('per-app override rejects foreign readback and never retries over a manual change',async()=>{
    for (const [callbackApp,readback] of [[66,0],[42,1],[42,2]]) {
        const {window,bridge}=setup();
        let notify,closed=0;
        const writes=[];
        window.SteamClient.Apps={
            RegisterForAppDetails(app,callback) {
                notify=callback;
                callback({unAppID:app,eEnableThirdPartyControllerConfiguration:1});
                return {unregister(){closed++;}};
            },
            SetThirdPartyControllerConfiguration(app,value) {
                writes.push([app,value]);
                notify({unAppID:callbackApp,eEnableThirdPartyControllerConfiguration:readback});
            }
        };
        const reply=await bridge(42,{gameOverride:'set',expected:1,value:0});
        assert.equal(reply.ok,false);
        assert.equal(closed,1);
        assert.deepEqual(writes,[[42,0]]);
    }
});

test('per-app override does not touch non-games, virtual targets or invalid preferences',async()=>{
    const {bridge,settings,lookups}=setupGameInput(1);
    for (const [id,target,expected,value] of [[769,null,1,0],[241100,null,1,0],[2970255736,null,1,0],
        [42,0,1,0],[42,null,-1,0],[42,null,1,3],[42,null,1,null]]) {
        assert.equal((await bridge(id,{gameOverride:'set',expected,value},target)).ok,false);
    }
    assert.deepEqual([settings,lookups],[[],[]]);
});

test('game mode enables Steam Input only for the requested game and waits for preference 2',async()=>{
    for (const prior of [0,1,2]) {
        const {bridge,settings,lookups,state,reads,writes}=setupGameInput(prior,{confirmAfter:3,previous:{bConfigurationEnabled:true}});
        assert.equal((await bridge(42,{gameInput:true},null)).ok,true);
        assert.equal(state.eEnableThirdPartyControllerConfiguration,2);
        assert.deepEqual(settings,prior===2 ? [] : [[42,2]]);
        assert.ok(lookups.length>=(prior===2 ? 1 : 4) && lookups.every(app=>app===42));
        assert.deepEqual([reads,writes],[[[42,3]],[]]);
    }
});

test('an acknowledged game preference change is insufficient without a confirmed enabled readback',async()=>{
    for (const readback of [0,undefined]) {
        const {bridge,window,settings,reads,writes}=setupGameInput(1,{confirmAfter:Infinity});
        const get=window.appDetailsStore.GetAppDetails;
        window.appDetailsStore.GetAppDetails=app=>{
            const state=get(app);
            if (settings.length) state.eEnableThirdPartyControllerConfiguration=readback;
            return state;
        };
        assert.equal((await bridge(42,{gameInput:true},null)).ok,false);
        assert.deepEqual(settings,[[42,2]]);
        assert.deepEqual([reads,writes],[[],[]]);
    }
});

test('game layout writes require both preference 2 and a strictly enabled controller',async()=>{
    const guarded={...choice,requireGameInput:true};
    for (const [prior,previous] of [
        [0,{bConfigurationEnabled:true}], [1,{bConfigurationEnabled:true}],
        [undefined,{bConfigurationEnabled:true}], [2,{bConfigurationEnabled:false}],
        [2,{bConfigurationEnabled:1}], [2,{}], [2,null], [2,new Error('unavailable')],
    ]) {
        const {bridge,settings,writes}=setupGameInput(prior,{previous,enabled:true});
        assert.equal((await bridge(42,guarded,null)).disabled,true);
        assert.deepEqual(settings,[]);
        assert.deepEqual(writes,[]);
    }
    const {bridge,settings,writes}=setupGameInput(2,{previous:{bConfigurationEnabled:true},enabled:true});
    assert.equal((await bridge(42,guarded,null)).verified,true);
    assert.deepEqual(settings,[]);
    assert.deepEqual(writes,[[42,3,choice.cloud,true,0]]);
});

test('a prior enable result cannot authorize a later write after an external change',async()=>{
    const {bridge,state,settings,writes}=setupGameInput(1,{
        previous:{bConfigurationEnabled:true},enabled:true,
    });
    assert.equal((await bridge(42,{gameInput:true},null)).ok,true);
    state.eEnableThirdPartyControllerConfiguration=0;
    assert.equal((await bridge(42,{...choice,requireGameInput:true},null)).disabled,true);
    assert.deepEqual(settings,[[42,2]]);
    assert.deepEqual(writes,[]);
});

test('game input subscriptions ignore other apps and unregister after success or timeout',async()=>{
    for (const callbackApp of [42,43]) {
        const {bridge,window,lookups,writes}=setupGameInput(2,{previous:{bConfigurationEnabled:true}});
        let deliver,closed=0;
        window.SteamClient.Apps={
            RegisterForAppDetails(app,callback) {
                assert.equal(app,42);
                deliver=callback;
                deliver({unAppID:42,eEnableThirdPartyControllerConfiguration:1});
                return {unregister(){ ++closed; }};
            },
            SetThirdPartyControllerConfiguration(app,value) {
                assert.deepEqual([app,value],[42,2]);
                deliver({unAppID:callbackApp,eEnableThirdPartyControllerConfiguration:2});
            },
        };
        assert.equal((await bridge(42,{gameInput:true},null)).ok,callbackApp===42);
        assert.equal(closed,1);
        assert.deepEqual([lookups,writes],[[],[]]);
    }
});

test('game input never changes the desktop, a shortcut or a global virtual target',async()=>{
    for (const [app,target] of [[0,null],[769,null],[241100,null],[2970255736,null],[42,0]]) {
        const {bridge,settings,writes,reads}=setupGameInput(1);
        assert.equal((await bridge(app,{gameInput:true},target)).ok,false);
        assert.equal((await bridge(app,{...choice,requireGameInput:true},target)).disabled,true);
        assert.deepEqual([settings,writes,reads],[[],[],[]]);
    }
});

test('game selection is not verified if the controller is disabled during readback',async()=>{
    for (const enabled of [false,undefined]) {
        const {bridge,writes}=setupGameInput(2,{previous:{bConfigurationEnabled:true},enabled});
        const result=await bridge(42,{...choice,requireGameInput:true},null);
        assert.equal(result.disabled,true);
        assert.notEqual(result.verified,true);
        assert.deepEqual(writes,[[42,3,choice.cloud,true,0]]);
    }
});

test('pause and resume retain the original per-app preference and reject an external change',async()=>{
    const state={eEnableThirdPartyControllerConfiguration:1};
    const writes=[];
    const window={ControllerStore:{},SteamClient:{Input:{},Apps:{
        SetThirdPartyControllerConfiguration(app,value){
            writes.push([app,value]);state.eEnableThirdPartyControllerConfiguration=value;
        }
    }},appDetailsStore:{GetAppDetails:()=>state}};
    const invoke=runInNewContext('('+code+')',{window,setTimeout:cb=>cb()});
    const prior=(await invoke(42,{gate:'read'})).prior;
    assert.equal(prior,1);
    assert.equal((await invoke(42,{gate:'set',value:0,expected:prior})).ok,true);
    assert.equal((await invoke(42,{gate:'set',value:prior,expected:0})).ok,true);
    state.eEnableThirdPartyControllerConfiguration=2;
    assert.equal((await invoke(42,{gate:'set',value:prior,expected:0})).ok,false);
    assert.deepEqual(writes,[[42,0],[42,1]]);
});

test('path match without positive selection is insufficient',async()=>{
    for(const selected of [false,null]){
        const {bridge}=setup({selected});
        assert.equal((await bridge(42,choice)).verified,false);
    }
});

test('the retired editor command cannot open, retarget, read or write on either route', async () => {
    const virtual={unVendorID:0x054c,unProductID:0x09cc,strSerialNumber:'020bf619a500',nControllerIndex:7};
    for (const [app,mode] of [[518030,null],[2970255736,1]]) {
        const reject=()=>assert.fail('opened or touched a Steam editor');
        const editor={EnsureEditingConfiguration:reject,ReloadEditingConfiguration:reject};
        const {window,reads,writes,bridge}=setup({controllerList:[device,virtual],editor});
        window.SteamClient.Apps={ShowControllerConfigurator:reject};
        const result=await bridge(app,{...choice,openEditor:true,refreshSaved:true},mode);
        assert.equal(result.requested,false);
        assert.equal(result.applied,false);
        assert.deepEqual([reads,writes],[[],[]]);
    }
});

test('native editor protects unfinished Steam edits and reports unavailable UI',async()=>{
    const {window,bridge}=setup({editor:{EditingConfigurationAppId:42,m_nEditNumber:3,m_nLastSavedEditNumber:2}});
    assert.equal((await bridge(42,{openEditor:true})).requested,false);
    window.SteamClient.Apps={ShowControllerConfigurator:()=>assert.fail('must not replace draft')};
    assert.equal((await bridge(42,{checkEditor:true})).editorBusy,true);
});

test('no matching output never opens app settings or assigns the physical pad',async()=>{
    const {window,bridge}=setup({controllerList:[device],editor:{EnsureEditingConfiguration:()=>assert.fail()}});
    const calls=[];
    window.SteamClient.Apps={ShowControllerConfigurator:a=>calls.push(a)};
    const result=await bridge(42,{openEditor:true},1);
    assert.equal(result.requested,false);
    assert.deepEqual(calls,[]);
});

test('enabled override still requires the physical device, never the virtual or remote pad',async()=>{
    const virtual={nControllerIndex:0,strSerialNumber:'02-0b-f6-19-a5-00'};
    const remote={nControllerIndex:1,bRemoteDevice:true};
    const pads=[virtual,remote,device];
    let enabled=false;
    const {bridge,reads,settings,writes,window}=setupGameInput(2,{
        controllerList:pads,recent:0,previous:()=>({bConfigurationEnabled:enabled})
    });
    const set=window.SteamClient.Apps.SetThirdPartyControllerConfiguration;
    window.SteamClient.Apps.SetThirdPartyControllerConfiguration=(app,v)=>{
        enabled=v===2;
        return set(app,v);
    };
    const result=await bridge(42,{gameInput:true});
    assert.equal(result.index,3);
    assert.deepEqual(settings,[[42,1],[42,2]]);
    assert.ok(reads.every(([,pad])=>pad===3));
    pads[2]={...device,strSerialNumber:'replacement'};
    assert.equal((await bridge(42,{...choice,requireGameInput:true,physical:result.physical})).disabled,true);
    pads.pop();
    assert.equal((await bridge(42,{gameInput:true})).connected,false);
    assert.deepEqual(writes,[]);
});

test('no successful gate for a still-disabled physical pad', async()=>{
    const {bridge,writes}=setupGameInput(2,{previous:{bConfigurationEnabled:false}});
    assert.equal((await bridge(42,{gameInput:true})).ok,false);
    assert.deepEqual(writes,[]);
});

test('global changes refresh only the pinned virtual cache and require native UI agreement',async()=>{
    const pad=virtualPads[1];
    for(const stale of [true,false]){
        const map=new Map([[42,'old'],[78,'other']]);
        const editor={m_mapCurrentSelectedConfigs:new Map([[pad.nControllerIndex,map],[3,new Map([[42,'real']])]]),
            async GetActiveConfigForApp(app,index){
                assert.equal(index,pad.nControllerIndex);
                assert.ok(!map.has(app));
                return {URL:stale?'old':choice.cloud,bSelected:true,bConfigurationEnabled:true,eSelectionType:1};
            }};
        const {bridge}=setup({controllerList:[device,pad],editor,enabled:true});
        assert.equal((await bridge(42,choice,1)).verified,!stale);
        assert.equal(map.get(78),'other');
        assert.equal(editor.m_mapCurrentSelectedConfigs.get(3).get(42),'real');
    }
    const {bridge}=setup({controllerList:[pad],enabled:true,selectionType:0});
    assert.equal((await bridge(42,choice,1)).verified,false);
});

test('virtual names use verified serial aliases, preserve physical and custom names, and require readback',async()=>{
    const labels=['Studio Virtual Xbox','Studio Virtual PS4','Studio Virtual NS','Studio Virtual DualSense','Studio Virtual DualSense Edge'];
    for (const [mode,pad] of virtualPads.entries()) {
        const alias=['296013F','02-0B-F6-19-A5-00','VIIPER-NS2PRO-00','A5:FA:9C:CF:92:00','A5:FE:9C:CF:92:00'][mode];
        for (const strSerialNumber of [alias,pad.strSerialNumber]) {
            const v={...pad,strSerialNumber,strName:['Xbox 360 Controller','PS4 手柄','Nintendo Switch 2 Pro Controller','DualSense Wireless Controller','DualSense Edge Wireless Controller'][mode]};
            const real={...v,strSerialNumber:'physical',nControllerIndex:1};
            const list=[v,real];
            const {bridge,window}=setup({controllerList:list});
            const calls=[];
            window.SteamClient.Input.SetControllerName=(i,name)=>calls.push([i,name]);
            assert.equal((await bridge(42,{rename:mode})).renamed,false);
            if (mode===0) {assert.equal(calls.length,0); list.pop();}
            else assert.deepEqual(calls,[[v.nControllerIndex,labels[mode]]]);
            window.SteamClient.Input.SetControllerName=(i,name)=>{assert.equal(i,v.nControllerIndex);v.strName=name;};
            assert.equal((await bridge(42,{rename:mode})).renamed,true);
            assert.equal(v.strName,labels[mode]);
            v.strName='Custom';
            assert.equal((await bridge(42,{rename:mode})).custom,true);
            assert.equal(v.strName,'Custom');
            assert.notEqual(real.strName,labels[mode]);
        }
    }
});

test('missing Steam methods stop selection before clearing an existing layout', async () => {
    for (const name of ['GetConfigForAppAndController','SetSelectedConfigForApp']) {
        const {window,bridge,writes}=setup({});
        let cleared=false;
        delete window.SteamClient.Input[name];
        window.SteamClient.Input.ClearSelectedConfigForApp=()=>{cleared=true};
        assert.equal((await bridge(42,choice)).incompatible,name);
        assert.equal(cleared,false);
        assert.deepEqual(writes,[]);
    }
});
test('legacy controller list works when the method is absent', async () => {
    const {window,bridge}=setup({});
    window.ControllerStore.GetControllers=null;
    window.ControllerStore.m_controllerList=[device];
    assert.equal((await bridge(42,choice)).verified,true);
});

test("closed desktop configurator with cached app ID accepts new T layout, live drafts remain protected",async()=>{
    let open=true,refreshes=0;
    const editor=editing({m_nEditNumber:36,m_nLastSavedEditNumber:36,ReloadEditingConfiguration(){refreshes++}});
    const {window,bridge,writes}=setup({editor,previous:{URL:"autosave://old.vdf"}});
    window.SteamUIStore.WindowStore={GetControllerConfiguratorWindowFromAppID:()=>open?{}:null};
    window.SteamClient.Apps={ShowControllerConfigurator:()=>true};
    assert.equal((await bridge(42,choice)).editorBusy,true);
    await bridge(42,{openEditor:true,refreshSaved:true});
    assert.equal(refreshes,0);
    open=false;
    editor.m_nEditNumber++;
    assert.equal((await bridge(42,choice)).editorBusy,true);
    assert.equal(writes.length,0);
    editor.m_nLastSavedEditNumber++;
    assert.equal((await bridge(42,choice)).verified,true);
    await bridge(42,{openEditor:true,refreshSaved:true});
    assert.equal(refreshes,0);
});

test('a live editor on the other controller cannot be retargeted by reopen',async()=>{
    const calls=[];
    const editor=editing({EditingConfigurationControllerIndex:20,
        EnsureEditingConfiguration:()=>calls.push("retarget"),
        ReloadEditingConfiguration:()=>calls.push("reload")});
    const {bridge,window}=setup({editor});
    window.SteamClient.Apps={ShowControllerConfigurator:()=>calls.push("show")};
    assert.equal((await bridge(42,{openEditor:true,refreshSaved:true})).requested,false);
    assert.equal((await bridge(42,{checkEditor:true})).editorBusy,true);
    assert.deepEqual(calls,[]);
});
test('production requests require a usable editor guard and preserve discovery',async()=>{
    for(const windows of [undefined, {GetControllerConfiguratorWindowFromAppID(){throw Error('changed API')}}]) {
        const {bridge,window,writes}=setup({previous:{URL:choice.cloud}});
        window.SteamUIStore.WindowStore=windows;
        assert.equal((await bridge(42,null)).url,choice.cloud);
        const result=await bridge(42,{...choice,protectEditor:true});
        assert.ok(result.incompatible || result.editorBusy);
        assert.deepEqual(writes,[]);
    }
});
test('live preview boolean and callable forms both preserve drafts',async()=>{
    for(const preview of [false,true,()=>false,()=>true]) {
        const editor=editing({EditingConfigurationAppId:0,BIsPreviewing:preview});
        const {bridge,writes}=setup({editor});
        const busy=typeof preview==='function' ? preview() : preview;
        const result=await bridge(42,{...choice,protectEditor:true});
        assert.equal(Boolean(result.editorBusy),busy);
        assert.equal(writes.length,busy?0:1);
    }
});
test('only selection can be confirmed without live binding evidence',async()=>{
    const {bridge}=setup({enabled:true,previous:{URL:choice.cloud,bSelected:true}});
    const result=await bridge(42,choice);
    assert.equal(result.selectionVerified,true);
    assert.equal(result.bindingsVerified,false);
});

test('background mirror checks editor without a pad, write or active selection',async()=>{
    const editor=editing({EditingConfigurationAppId:42});
    const {bridge,reads,writes}=setup({controllerList:[],editor});
    assert.equal((await bridge(42,{checkEditor:true})).editorBusy,true);
    editor.EditingConfigurationAppId=0;
    assert.equal((await bridge(42,{checkEditor:true})).editorBusy,false);
    assert.deepEqual([reads,writes],[[],[]]);
});

{
const mirror={protectEditor:true,physicalMirror:true,stem:'_studio_physical',cloud:'usercloud://sisr studio/_studio_physical',controllerType:'controller_ps4'};
const physical={strSerialNumber:'Real',nControllerIndex:3,eControllerType:34};
const virtual={unVendorID:0x054c,unProductID:0x09cc,strSerialNumber:'020bf619a500',nControllerIndex:5};
const source={strSerialNumber:'GIHSRCDS4',nControllerIndex:7,eControllerType:34};
test('a relay appearing while the old physical slot remains does not target the wrong controller',async()=>{
 const pads=[physical], editor={EditingConfigurationAppId:0};
 const {bridge,writes}=setup({editor,controllerList:pads,previous(){pads.push(source);return {eSelectionType:1};},enabled:true});
 const result=await bridge(42,mirror);
 assert.equal(writes.length,0,JSON.stringify({result,writes}));
});
test('a disconnected relay cannot provide autosave for another controller',async()=>{
 const pads=[virtual,source],editor={EditingConfigurationAppId:0};
 const {bridge,window}=setup({editor,controllerList:pads});
 window.SteamClient.Input.GetConfigForAppAndController=async(app,i)=>{
  if(i===source.nControllerIndex){pads.pop();return {URL:'autosave://dead-bridge.vdf'};}
  return {URL:'usercloud://sisr studio/old'};
 };
 const result=await bridge(42,null,1);
 assert.ok(!result.sourceUrl, JSON.stringify(result));
});
test('game preference not changed after editor opens during detail registration',async()=>{
 const editor={EditingConfigurationAppId:0};
 const {bridge,window}=setup({editor,controllerList:[physical],previous:{bConfigurationEnabled:true}});
 const calls=[]; let cb;
 window.SteamClient.Apps={
  RegisterForAppDetails(app,f){cb=f;editor.EditingConfigurationAppId=42;f({unAppID:42,eEnableThirdPartyControllerConfiguration:0});return{unregister(){}};},
  SetThirdPartyControllerConfiguration(app,value){calls.push([app,value]);cb({unAppID:42,eEnableThirdPartyControllerConfiguration:value});},
 };
 const result=await bridge(42,{gameInput:true,protectEditor:true});
 assert.equal(calls.length,0,JSON.stringify({result,calls}));
});
test('a known-stale active-config response must not be flagged mirror verified',async()=>{
 const editor={EditingConfigurationAppId:0,GetActiveConfigForApp(){return {URL:'usercloud://stale',bConfigurationEnabled:true,bSelected:true,eSelectionType:0}}};
 const {bridge}=setup({editor,controllerList:[source],enabled:true});
 const result=await bridge(42,mirror);
 assert.notEqual(result.verified,true,JSON.stringify(result));
});
test('controller lost while ensuring editing configuration must not be reported as targeted',async()=>{
 const pads=[virtual];
 const editor={EditingConfigurationAppId:0,EnsureEditingConfiguration(){pads.pop();}};
 const {bridge,window}=setup({editor,controllerList:pads});
 window.SteamClient.Apps={ShowControllerConfigurator:()=>true};
 const result=await bridge(42,{openEditor:true,refreshSaved:true},1);
 assert.notEqual(result.targeted,true,JSON.stringify(result));
});
test('a stale editor object cannot authorize a mirror after a new live editor appears',async()=>{
 const editor={EditingConfigurationAppId:0};
 let window;
 const mock=setup({editor,controllerList:[source],enabled:true,previous(){window.controllerConfiguratorStore={EditingConfigurationAppId:42,m_nEditNumber:2,m_nLastSavedEditNumber:1};return {eSelectionType:1}}});
 window=mock.window;
 const result=await mock.bridge(42,mirror);
 assert.equal(mock.writes.length,0,JSON.stringify({result,writes:mock.writes}));
});
}

{
    const layout={...choice,physicalMirror:true,protectEditor:true,controllerType:'controller_ps4'};
    const relay={strSerialNumber:'GIHSRCDS4',nControllerIndex:7,eControllerType:34};
    const inspect={inspectMirror:true,protectEditor:true};
    test('a mirror inspection never writes and binds the exact source controller and URL',async()=>{
        const before='usercloud://42/old';
        const {writes,bridge}=setup({editor:{EditingConfigurationAppId:0},controllerList:[relay],
            previous:{URL:before,eSelectionType:1},enabled:true});
        const checked=await bridge(42,inspect);
        assert.equal(writes.length,0);
        assert.equal(checked.mirrorGuard.url,before);
        assert.ok(checked.mirrorGuard.identity);
        assert.equal((await bridge(42,{...layout,mirrorGuard:checked.mirrorGuard})).verified,true);
        assert.equal(writes.length,1);
    });
    for(const change of ['url','identity','read error','editor']) {
        test('a changed physical selection blocks the mirror write: '+change,async()=>{
            const editor={EditingConfigurationAppId:0};
            const pads=[{...relay}];
            let url='usercloud://42/old';
            const {writes,bridge}=setup({editor,controllerList:pads,previous(){
                if(!url) throw Error('disconnected');
                return {URL:url};
            }});
            const {mirrorGuard}=await bridge(42,inspect);
            assert.ok(mirrorGuard);
            if(change==='url') url='autosave://D:/Steam/42/new.vdf';
            if(change==='read error') url='';
            if(change==='identity') pads[0].strSerialNumber='GIHSRCDS4NEW';
            if(change==='editor') editor.EditingConfigurationAppId=42;
            const result=await bridge(42,{...layout,mirrorGuard});
            assert.equal(writes.length,0);
            assert.ok(result.editorBusy || result.mirrorChanged);
        });
    }
    test('ambiguous source relays do not identify a safe mirror target',async()=>{
        const {bridge,writes}=setup({editor:{EditingConfigurationAppId:0},controllerList:[relay,{...relay,nControllerIndex:8}]});
        assert.equal((await bridge(42,inspect)).mirrorChanged,true);
        assert.equal(writes.length,0);
    });
}


// Exercise discovery and selection as separate calls, like the Rust transport.
for (const change of ['newer selection','new generation','read error','malformed read','null guard']) {
    test('main selection preserves a newer controller or layout: '+change,async()=>{
        const pad={...virtualPads[1]}, editor={EditingConfigurationAppId:0};
        let cfg={URL:'usercloud://42/old',eSelectionType:1,bSelected:true,bConfigurationEnabled:true};
        const {bridge,writes}=setup({editor,controllerList:[pad],enabled:true,previous(){
            if (cfg instanceof Error) throw cfg;
            return cfg;
        }});
        const active=await bridge(42,null,1);
        assert.equal(active.primaryGuard.url,cfg.URL);
        assert.ok(active.primaryGuard.identity);
        if (change==='newer selection') cfg.URL='autosave://D:/Steam/42/newer.vdf';
        if (change==='new generation') pad.strSerialNumber='020bf619a501';
        if (change==='read error') cfg=new Error('unavailable');
        if (change==='malformed read') cfg={URL:52,bSelected:true};
        const primaryGuard=change==='null guard' ? null : active.primaryGuard;
        const result=await bridge(42,{...choice,protectEditor:true,primaryGuard},1);
        assert.equal(result.preferSteam,true);
        assert.notEqual(result.verified,true);
        assert.deepEqual(writes,[]);
    });
}

test('main selection accepts a pinned URL or a positively unassigned controller',async()=>{
    for(const previous of [null,{bSelected:false},{URL:''},{URL:'usercloud://42/before'}]){
        const {bridge,writes}=setup({editor:{EditingConfigurationAppId:0},
            controllerList:[virtualPads[1]],enabled:true,previous});
        const {primaryGuard}=await bridge(42,null,1);
        assert.equal(primaryGuard.url,previous?.URL ?? '');
        const result=await bridge(42,{...choice,protectEditor:true,primaryGuard},1);
        assert.equal(result.verified,true);
        assert.deepEqual(writes,[[42,5,choice.cloud,true,1]]);
    }
});

test('unexpected Steam configuration objects cannot authorize assignment',async()=>{
    for(const previous of [undefined,{},false,{URL:40},{bSelected:true}]) {
        const {bridge,writes}=setup({editor:{EditingConfigurationAppId:0},
            controllerList:[virtualPads[1]],enabled:true,previous});
        const {primaryGuard}=await bridge(42,null,1);
        assert.equal(primaryGuard,null);
        assert.equal((await bridge(42,{...choice,protectEditor:true,primaryGuard},1)).preferSteam,true);
        assert.deepEqual(writes,[]);
    }
});

test('game selection cannot reuse a newer layout during or after Steam Input enablement',async()=>{
    for (const when of ['before','after','unchanged']) {
        const cfg={URL:'usercloud://42/old',eSelectionType:1,bConfigurationEnabled:true};
        const {bridge,writes,settings}=setupGameInput(1,{
            previous:()=>cfg,enabled:true,editor:{EditingConfigurationAppId:0}
        });
        const {primaryGuard}=await bridge(42,null);
        if (when==='before') cfg.URL='usercloud://42/changed';
        const enabled=await bridge(42,{gameInput:true,protectEditor:true,primaryGuard});
        if (when==='before') {
            assert.equal(enabled.preferSteam,true);
            assert.deepEqual(settings,[]);
        } else {
            assert.equal(enabled.ok,true);
            if (when==='after') cfg.URL='usercloud://42/changed';
            const reply=await bridge(42,{...choice,requireGameInput:true,physical:enabled.physical,
                protectEditor:true,primaryGuard});
            assert.equal(reply.verified,when==='unchanged');
        }
        assert.equal(writes.length,when==='unchanged'?1:0);
    }
});

for(const check of ['enabled unknown','scope unknown','scope mismatch','UI scope mismatch','type confirmed','device confirmed']){
    test('physical mirror readback: '+check,async()=>{
        const selection=check==='type confirmed'?0:1;
        const scope=check==='scope mismatch'?0:check==='scope unknown'?null:selection;
        const editor={EditingConfigurationAppId:0};
        if (check==='UI scope mismatch') editor.GetActiveConfigForApp=()=>({
            URL:choice.cloud,bConfigurationEnabled:true,bSelected:true,eSelectionType:0
        });
        const {bridge,writes}=setup({editor,controllerList:[{strSerialNumber:'GIHSRCDS4',nControllerIndex:7}],
            previous:{URL:'usercloud://42/old',eSelectionType:selection},
            enabled:check==='enabled unknown'?undefined:true,selectionType:scope});
        const {mirrorGuard}=await bridge(42,{inspectMirror:true,protectEditor:true});
        const result=await bridge(42,{...choice,physicalMirror:true,protectEditor:true,mirrorGuard});
        assert.equal(result.verified,check.endsWith('confirmed'));
        assert.deepEqual(writes,[[42,7,choice.cloud,true,selection]]);
    });
}

test('Delay recovery distinguishes unknown editor state, preview and confirmed idle',async()=>{
    for (const [editor,known,busy] of [
        [undefined,false,false],[{},false,false],
        [{EditingConfigurationAppId:0},true,false],
        [{EditingConfigurationAppId:42},true,true],
        [{EditingConfigurationAppId:0,BIsPreviewing:true},true,true],
        [{EditingConfigurationAppId:0,m_nEditNumber:2,m_nLastSavedEditNumber:1},true,true],
    ]) {
        const {bridge,writes}=setup({editor,previous:{URL:choice.cloud}});
        const r=await bridge(42,null);
        assert.equal(r.editorKnown,known);
        assert.equal(r.editorBusy,busy);
        assert.deepEqual(writes,[]);
    }
});

// Windows can withhold the XUSB serial from Steam. In that case the only
// trustworthy pin is the newly appeared controller within this Steam session.
test('anonymous Xbox relay never impersonates the game output',async()=>{
    const output={nControllerIndex:1,nXInputIndex:0,strSerialNumber:'45e-28e-9e782ab',unVendorID:0x45e,unProductID:0x28e,eControllerType:31};
    const relay={...output,nControllerIndex:0,nXInputIndex:1};
    const pads=[output];
    const {bridge,writes,reads}=setup({controllerList:pads,enabled:true,typeName:()=>'controller_xbox360',editor:{EditingConfigurationAppId:0},previous:{URL:'usercloud://42/layout',eSelectionType:1}});
    const before=(await bridge(0,{snapshotXbox:true})).xbox;
    pads.unshift(relay);
    const fresh=(await bridge(0,{snapshotXbox:true})).xbox.filter(x=>!before.includes(x));
    assert.equal(fresh.length,1);
    const hint=fresh[0];
    assert.equal((await bridge(42,null,0,false)).connected,false);
    const primary=await bridge(42,null,0,hint);
    assert.deepEqual(reads,[[42,1],[42,0]]);
    assert.equal(primary.mirrorGuard.identity,hint);
    const check=await bridge(42,{inspectMirror:true,relayModel:0},null,hint);
    assert.equal(check.sharedXbox,true);
    const copy={...choice,controllerType:'controller_xbox360',physicalMirror:true,relayModel:0,mirrorGuard:check.mirrorGuard};
    assert.equal((await bridge(42,copy,null,hint)).mirrorChanged,true);
    assert.equal(writes.length,0);
    assert.equal((await bridge(42,{...copy,sharedXbox:true},null,hint)).verified,true);
    assert.deepEqual(writes,[[42,0,choice.cloud,true,1]]);
    pads.shift();
    assert.equal((await bridge(42,null,0,hint)).connected,false);
    assert.equal((await bridge(42,copy,null,hint)).connected,false);
    assert.equal(writes.length,1);
});

test('a DS4 relay never changes the type assignment used by other DS4 controllers',async()=>{
    const output=virtualPads[1];
    const relay={...output,nControllerIndex:6,strSerialNumber:'1111C1EA054CD4A1',eControllerType:34};
    const other={...output,...device};
    for (const previous of [null,{URL:''},{URL:'usercloud://42/independent',eSelectionType:0}]) {
        const {bridge,writes}=setup({controllerList:[output,other,relay],recent:other.nControllerIndex,
            editor:{EditingConfigurationAppId:0},previous,enabled:true});
        const {mirrorGuard}=await bridge(42,{inspectMirror:true,protectEditor:true,relayModel:1});
        assert.ok(mirrorGuard);
        const copy={...choice,physicalMirror:true,protectEditor:true,controllerType:'controller_ps4',
            stem:'_studio_physical',cloud:'usercloud://42/_studio_physical',mirrorGuard,relayModel:1};
        assert.equal((await bridge(42,copy)).verified,true);
        assert.deepEqual(writes,[[42,relay.nControllerIndex,copy.cloud,true,1]]);
    }
});

test('a direct mirror requires one physical pad and retains its previous scope',async()=>{
    const pads=[virtualPads[1],device], editor={EditingConfigurationAppId:0};
    const inspect={inspectMirror:true,protectEditor:true};
    const {bridge,writes}=setup({controllerList:pads,recent:device.nControllerIndex,
        editor,previous:null,enabled:true,selectionType:0});
    const {mirrorGuard}=await bridge(42,inspect);
    assert.ok(mirrorGuard);
    const copy={...choice,physicalMirror:true,protectEditor:true,mirrorGuard};
    pads.push({...device,nControllerIndex:4,strSerialNumber:'Other'});
    assert.equal((await bridge(42,inspect)).mirrorChanged,true);
    assert.equal((await bridge(42,copy)).mirrorChanged,true);
    assert.deepEqual(writes,[]);
    pads.pop();
    assert.equal((await bridge(42,copy)).verified,true);
    assert.deepEqual(writes,[[42,device.nControllerIndex,choice.cloud,true,0]]);
});

async function sharedXboxSetup(options={}) {
    const relay={...virtualPads[0],eControllerType:31,nControllerIndex:0};
    const pads=[relay];
    const editor={EditingConfigurationAppId:0};
    const mock=setup({controllerList:pads,editor,typeName:()=>'controller_xbox360',enabled:true,
        previous:{URL:'usercloud://42/old',eSelectionType:1},...options});
    const [hint]=(await mock.bridge(0,{snapshotXbox:true})).xbox;
    pads.push({...relay,nControllerIndex:1});
    const inspect={inspectMirror:true,relayModel:0,protectEditor:true};
    const {mirrorGuard,sharedXbox}=await mock.bridge(42,inspect,null,hint);
    assert.equal(sharedXbox,true);
    const copy={...choice,physicalMirror:true,protectEditor:true,controllerType:'controller_xbox360',
        relayModel:0,mirrorGuard,sharedXbox};
    return {...mock,relay,pads,editor,inspect,hint,copy};
}

test('a shared Xbox mirror pins both owners even if their serial and URL stay unchanged',async()=>{
    for (const when of ['during inspection','after inspection','before write','during readback']) {
        const {bridge,writes,pads,editor,inspect,hint,copy,window}=await sharedXboxSetup();
        const active=await bridge(42,null,0,hint);
        assert.deepEqual(active.mirrorGuard,copy.mirrorGuard);
        assert.equal(copy.mirrorGuard.sharedXboxPeer,active.primaryGuard.identity);
        const replace=()=>{pads[1]={...pads[1],nControllerIndex:9};};
        if (when==='during inspection') {
            const read=window.SteamClient.Input.GetConfigForAppAndController;
            window.SteamClient.Input.GetConfigForAppAndController=(...args)=>{replace();return read(...args);};
            assert.equal((await bridge(42,inspect,null,hint)).mirrorChanged,true);
        } else if (when==='after inspection') {
            replace();
        } else if (when==='before write') {
            editor.m_mapCurrentSelectedConfigs={get:()=>({delete:replace})};
        } else {
            const set=window.SteamClient.Input.SetSelectedConfigForApp;
            window.SteamClient.Input.SetSelectedConfigForApp=(...args)=>{set(...args);replace();};
        }
        const result=await bridge(42,copy,null,hint);
        assert.equal(result.mirrorChanged,true);
        assert.notEqual(result.verified,true);
        assert.equal(writes.length,when==='during readback'?1:0);
    }
});

test('a second Xbox with an unrecognized output serial cannot claim a shared key',async()=>{
    const pads=[{...virtualPads[0],strSerialNumber:'45e-28e-bada55',nControllerIndex:0}];
    const {bridge,writes}=setup({controllerList:pads,previous:null,editor:{EditingConfigurationAppId:0}});
    const [hint]=(await bridge(0,{snapshotXbox:true})).xbox;
    const inspect={inspectMirror:true,relayModel:0,protectEditor:true};
    assert.equal((await bridge(42,inspect,null,hint)).sharedXbox,false);
    pads.push({...pads[0],nControllerIndex:2});
    assert.equal((await bridge(42,inspect,null,hint)).mirrorChanged,true);
    assert.deepEqual(writes,[]);
});

test('a third Xbox owner cannot turn a shared selection into a private mirror',async()=>{
    for (const when of ['inspection','before write','during readback']) {
        const {bridge,writes,pads,relay,editor,inspect,hint,copy,window}=await sharedXboxSetup();
        const arrive=()=>pads.push({...relay,nControllerIndex:2});
        if (when==='inspection') {
            arrive();
            assert.equal((await bridge(42,inspect,null,hint)).mirrorChanged,true);
            assert.equal((await bridge(42,{...copy,sharedXbox:false},null,hint)).mirrorChanged,true);
        } else if (when==='before write') {
            editor.m_mapCurrentSelectedConfigs={get:()=>({delete:arrive})};
        } else {
            const set=window.SteamClient.Input.SetSelectedConfigForApp;
            window.SteamClient.Input.SetSelectedConfigForApp=(...args)=>{set(...args);arrive();};
        }
        const result=await bridge(42,copy,null,hint);
        assert.equal(result.mirrorChanged,true);
        assert.notEqual(result.verified,true);
        assert.equal(writes.length,when==='during readback'?1:0);
    }
});

test('a shared Xbox key must never select an internal file',async()=>{
    const {bridge,writes,hint,copy}=await sharedXboxSetup();
    for (const stem of ['_studio_physical','_STUDIO_VIRTUAL','_studio_physical_1798161248_3']) {
        const result=await bridge(42,{...copy,stem,cloud:'usercloud://42/'+stem},null,hint);
        assert.equal(result.mirrorChanged,true);
    }
    assert.deepEqual(writes,[]);
});

for (const state of ['scope missing','scope changed','enablement missing','UI scope changed','UI stale','confirmed']) {
    test('shared Xbox verification requires device scope and enabled selection: '+state,async()=>{
        const {bridge,writes,hint,copy,editor}=await sharedXboxSetup({
            selectionType:state==='scope missing'?null:state==='scope changed'?0:1,
            enabled:state==='enablement missing'?undefined:true,
        });
        editor.GetActiveConfigForApp=()=>({URL:state==='UI stale'?'usercloud://42/stale':choice.cloud,
            bSelected:true,bConfigurationEnabled:true,eSelectionType:state==='UI scope changed'?0:1});
        const result=await bridge(42,copy,null,hint);
        assert.equal(result.verified,state==='confirmed');
        assert.deepEqual(writes,[[42,0,choice.cloud,true,1]]);
    });
}

test('unknown XInput hardware invalidates a relay snapshot', async()=>{
    const controllerList=[{nControllerIndex:0,strSerialNumber:'outside',unVendorID:0x45e,unProductID:0x28e,eControllerType:31}];
    const {bridge,writes}=setup({controllerList});
    assert.equal((await bridge(0,{snapshotXbox:true})).xbox,null);
    assert.equal(writes.length,0);
});
test('fallback Xbox serial can be the source of a PS output', async()=>{
    const pads=[{nControllerIndex:7,strSerialNumber:'45e-28e-9e782ab',unVendorID:0x45e,unProductID:0x28e,eControllerType:31},
        {nControllerIndex:4,strSerialNumber:'1111020BF619A500',unVendorID:0x54c,unProductID:0x09cc,eControllerType:34}];
    const {bridge,reads}=setup({controllerList:pads,editor:{EditingConfigurationAppId:0},previous:{URL:'usercloud://42/layout'}});
    const [hint]=(await bridge(0,{snapshotXbox:true})).xbox;
    const primary=await bridge(42,null,1,hint);
    assert.equal(primary.mirrorGuard.identity,hint);
    const peer=await bridge(42,{inspectMirror:true,relayModel:0},null,hint);
    assert.equal(peer.sharedXbox,false);
    assert.deepEqual(reads,[[42,4],[42,7],[42,7]]);
});

const selectedGordon = {vid:0x28de,pid:0x1142,serial:"",token:"Receiver/01"};
const selectedSony = {vid:0x054c,pid:0x09cc,serial:"AA-BB-CC-DD-EE-FF",token:"HID/Sony"};
const checkPhysical = {checkPhysical:true,protectEditor:true};
const releasePhysical = {releasePhysical:true,protectEditor:true,global:true};
const inspectPhysical = {inspectMirror:true,protectEditor:true};
const scURL = "usercloud://sisr studio/_studio_physical";
function multiPad() {
    const out = {nControllerIndex:1,unVendorID:0x045e,unProductID:0x028e,eControllerType:31,strSerialNumber:"296013F"};
    const sc = {nControllerIndex:2,unVendorID:0x28de,unProductID:0x1102,eControllerType:2,strSerialNumber:"SC1"};
    const ps = {nControllerIndex:3,unVendorID:0x054c,unProductID:0x09cc,eControllerType:34,strSerialNumber:"aabbccddeeff"};
    const controllers = [out,sc,ps];
    const editor = {EditingConfigurationAppId:0};
    const types = {31:"controller_xbox360",34:"controller_ps4",2:"controller_steamcontroller_gordon"};
    const {window,bridge,writes} = setup({editor,controllerList:controllers,recent:3,typeName:t=>types[t]});
    const configs = new Map([[1,"usercloud://sisr studio/1"], [2,"default://sisr studio"], [3,"usercloud://sisr studio/Sony"]]
        .map(([slot,URL])=>[slot,{URL,eSelectionType:0,bConfigurationEnabled:true,bSelected:true}]));
    const input=window.SteamClient.Input;
    input.GetConfigForAppAndController = (app,index)=>configs.get(index);
    input.SetSelectedConfigForApp = (app,index,URL,enabled,scope)=>{
        assert.equal(scope,1,"only the device scope may change");
        writes.push([app,index,URL,enabled,scope]);
        configs.set(index,{URL,bConfigurationEnabled:enabled,bSelected:true,eSelectionType:scope});
    };
    const request = (pad,action,target=null)=>bridge(42,action,target,null,pad);
    const select = async pad => {
        const {controllerType,mirrorGuard}=await request(pad,inspectPhysical);
        return request(pad,{...choice,controllerType,mirrorGuard,physicalMirror:true,protectEditor:true,
            cloud:scURL,stem:"_studio_physical"});
    };
    return {window,editor,controllers,configs,input,writes,request,select,bridge};
}

test("Gordon desktop override keeps the active game's layout and other physical devices untouched", async()=>{
    const {bridge,configs,writes,editor}=multiPad();
    const call=(action,pad=selectedGordon,app=413080)=>bridge(app,
        {...action,gordonDesktop:true,protectEditor:true},null,null,pad);
    const inspect={inspectMirror:true};
    configs.get(2).URL="local://controller_base/desktop_steamcontroller_gordon.vdf";
    const {mirrorGuard,controllerType}=await call(inspect);
    assert.ok(mirrorGuard);
    const stem="_studio_gordon_empty", cloud="usercloud://413080/"+stem;
    const action={mirrorGuard,controllerType,stem,cloud,physicalMirror:true};
    assert.equal((await call(inspect,selectedSony)).disabled,true);
    assert.equal((await call(action,selectedGordon,42)).disabled,true);
    editor.EditingConfigurationAppId=413080;
    assert.equal((await call(action)).editorBusy,true);
    editor.EditingConfigurationAppId=0;
    configs.get(2).bConfigurationEnabled=false;
    assert.equal((await call(action)).disabled,true);
    configs.get(2).bConfigurationEnabled=true;
    assert.equal(writes.length,0);
    assert.equal((await call(action)).verified,true);
    assert.deepEqual(writes,[[413080,2,cloud,true,1]]);
    assert.equal((await call(action)).mirrorChanged,true);
    assert.equal(writes.length,1);
});

test("physical selection ignores most recent pad, pins Gordon and restores only the changed device",async()=>{
    const {request,select,writes,configs}=multiPad();
    assert.equal((await request(selectedGordon,checkPhysical)).physicalReady,true);
    const active=await request(selectedGordon,null,0);
    assert.equal(active.selectedPhysical,true);
    assert.equal(active.sourceUrl,configs.get(2).URL);
    const inspected=await request(selectedGordon,inspectPhysical);
    assert.equal(inspected.controllerType,"controller_steamcontroller_gordon");
    assert.deepEqual(inspected.mirrorGuard,active.mirrorGuard);
    assert.equal(writes.length,0);
    assert.equal((await select(selectedGordon)).verified,true);
    assert.equal((await request(selectedGordon,releasePhysical)).released,true);
    assert.equal((await request(selectedSony,inspectPhysical)).controllerType,"controller_ps4");
    assert.equal((await request(selectedSony,inspectPhysical)).selectedPhysical,false);
    assert.equal((await select(selectedSony)).verified,true);
    assert.equal((await select(selectedSony)).verified,true);
    assert.equal((await request(selectedSony,releasePhysical)).released,true);
    assert.deepEqual(writes.map(w=>w.slice(1,3)),[[2,scURL],[2,"default://sisr studio"],[3,scURL],[3,scURL],[3,"usercloud://sisr studio/Sony"]]);
});
test("identical physical models require a unique verified serial and a unique Steam device key",async()=>{
    const {request,controllers,writes}=multiPad();
    const other = {...controllers[2],strSerialNumber:"112233445566",nControllerIndex:4};
    controllers.push(other);
    assert.equal((await request({...selectedSony,serial:""},checkPhysical)).ambiguousPhysical,true);
    assert.equal((await request(selectedSony,checkPhysical)).physicalReady,true);
    other.strSerialNumber = "AA:BB:CC:DD:EE:FF";
    assert.equal((await request(selectedSony,inspectPhysical)).ambiguousPhysical,true);
    assert.equal((await request(selectedSony,releasePhysical)).released,false);
    assert.equal((await request({...selectedSony,serial:"unrelated"},checkPhysical)).selectedMissing,true);
    assert.equal(writes.length,0);
});
test("a selected pad cannot be replaced in flight or matched to a virtual/remote/relay device",async()=>{
    for (const changed of [{strSerialNumber:"other"},{strSerialNumber:"1111C1EA054CD4A1"},{bRemoteDevice:true},{strName:"Studio Virtual PS4"}]) {
        const {request,input,controllers,configs,writes}=multiPad();
        const {mirrorGuard}=await request(selectedSony,inspectPhysical);
        input.GetConfigForAppAndController=()=>{Object.assign(controllers[2],changed);return configs.get(3);};
        assert.notEqual((await request(selectedSony,{...choice,mirrorGuard,physicalMirror:true})).applied,true);
        assert.equal((await request(selectedSony,checkPhysical)).physicalReady,false);
        assert.equal(writes.length,0);
    }
});
test("release respects an active editor, a subsequent native choice, and rejection",async()=>{
    const {request,select,editor,configs,writes,input}=multiPad();
    assert.equal((await select(selectedSony)).verified,true);
    editor.EditingConfigurationAppId=42;
    assert.equal((await request(selectedSony,checkPhysical)).editorBusy,true);
    assert.equal((await request(selectedSony,releasePhysical)).editorBusy,true);
    editor.EditingConfigurationAppId=0;
    input.SetSelectedConfigForApp=()=>false;
    assert.equal((await request(selectedSony,releasePhysical)).rejected,true);
    configs.get(3).URL="usercloud://sisr studio/native";
    assert.equal((await request(selectedSony,releasePhysical)).unchanged,true);
    assert.equal(writes.length,1);
});
test("old Studio mirror is reset only on an explicit global release for that pad",async()=>{
    const {request,configs,writes}=multiPad();
    configs.get(2).URL=scURL+".vdf";
    assert.equal((await request(selectedGordon,{...releasePhysical,global:false})).unchanged,true);
    assert.equal((await request(selectedSony,releasePhysical)).unchanged,true);
    assert.equal(writes.length,0);
    assert.equal((await request(selectedGordon,releasePhysical)).released,true);
    assert.deepEqual(writes,[[42,2,"default://sisr studio",true,1]]);
});

test("DS4 USB and Steam IDs can differ but an unverified second DS4 always blocks writes",async()=>{
    const {request,controllers,writes}=multiPad();
    const ds4={...selectedSony,pid:0x05c4,serial:""};
    assert.equal((await request(ds4,checkPhysical)).physicalReady,true);
    controllers.push({...controllers[2],unProductID:0x05c4,nControllerIndex:4,strSerialNumber:"001122334455"});
    assert.equal((await request(ds4,checkPhysical)).ambiguousPhysical,true);
    assert.equal((await request({...ds4,serial:"001122334455"},checkPhysical)).physicalReady,true);
    assert.equal((await request({...ds4,serial:"other"},checkPhysical)).selectedMissing,true);
    assert.equal(writes.length,0);
});
test("game-mode direct write and release never change the type-wide selection",async()=>{
    const {request,configs,writes}=multiPad();
    const {primaryGuard}=await request(selectedSony,null);
    assert.equal((await request(selectedSony,{...choice,primaryGuard})).verified,true);
    assert.equal(configs.get(3).URL,choice.cloud);
    assert.equal((await request(selectedSony,{...releasePhysical,global:false})).released,true);
    assert.deepEqual(writes,[[42,3,choice.cloud,true,1],[42,3,"usercloud://sisr studio/Sony",true,1]]);
});
