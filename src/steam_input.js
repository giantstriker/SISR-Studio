async (app, choice, target = null) => {
    const input = window.SteamClient?.Input;
    if (!input || !window.ControllerStore) throw Error("Steam Input");
    const store = window.ControllerStore;
    let subscription, details;
    const disabled = {connected:true, applied:false, disabled:true};
    const preference = () => (subscription ? details : window.appDetailsStore?.GetAppDetails(app))?.eEnableThirdPartyControllerConfiguration;
    const pause = () => new Promise(resolve => setTimeout(resolve,80));
    try {
    if (choice?.gameInput || choice?.requireGameInput) {
        if (target !== null || !Number.isInteger(app) || app <= 0 || app >= 0x80000000 ||
            [769,241100,250820,413080,413090,443510,588460].includes(app))
            return {ok:false,disabled:true};
    }
    if (choice?.gate) {
        const get = () => window.appDetailsStore?.GetAppDetails(app)?.eEnableThirdPartyControllerConfiguration;
        const prior=get();
        if (!Number.isInteger(prior) || typeof window.SteamClient.Apps?.SetThirdPartyControllerConfiguration !== "function") return {ok:false};
        if (choice.gate==="read") return {ok:true,prior};
        const target=choice.value;
        if(prior===target) return {ok:true};
        if(prior!==choice.expected || ![0,1,2].includes(target)) return {ok:false,changed:true,prior};
        await window.SteamClient.Apps.SetThirdPartyControllerConfiguration(app,target);
        for(let n=0;n<10;n++){
            await new Promise(resolve=>setTimeout(resolve,80));
            if(get()===target) return {ok:true};
        }
        return {ok:false};
    }

    // Global layouts belong to one local output, even when a real pad has the same VID/PID.
    const profiles = [
        [0x045e, 0x028e, ["45e-28e-9e782ab", "296013f"]],
        [0x054c, 0x09cc, ["020bf619a500", "1111020bf619a500"]],
        [0x057e, 0x2069, ["viiperns2pro"]],
        [0x054c, 0x0ce6, ["dsa5fa9ccf9200","a5fa9ccf9200","0092cf9cfaa5","e55701gtd1190a500","e55700gtd1190a500"]],
        [0x054c, 0x0df2, ["dsea5fe9ccf9200","a5fe9ccf9200","0092cf9cfea5","e55e01gtd1190a500","e55e00gtd1190a500"]]
    ];
    const virtual = profiles.flatMap(p => p[2]);
    const serialOf = c => {
        const serial = String(c.strSerialNumber ?? "").trim().toLowerCase();
        if (/^(?:[a-f0-9]{2}[:-]){5}[a-f0-9]{2}$/.test(serial)) return serial.replace(/[:-]/g,"");
        if (/^viiper-ns2pro-0[0-9a-f]$/.test(serial)) return "viiperns2pro";
        return serial;
    };
    if (Number.isInteger(choice?.rename)) {
        const mode = choice.rename;
        const profile = profiles[mode];
        if (!profile) return {renamed:false};
        const label = ["Studio Virtual Xbox","Studio Virtual PS4","Studio Virtual NS","Studio Virtual DualSense","Studio Virtual DualSense Edge"][mode];
        const candidate = () => {
            const same = Array.from(store.GetControllers?.() ?? store.m_controllerList ?? [])
                .filter(p => !p.bRemoteDevice && p.unVendorID === profile[0] && p.unProductID === profile[1]);
            const matches = same.filter(p => profile[2].includes(serialOf(p)));
            if (matches.length !== 1 || (mode === 0 && same.length !== 1)) return;
            const i = matches[0].nControllerIndex;
            if (Number.isInteger(i) && i >= 0) return matches[0];
        };
        const p = candidate();
        if (!p) return {renamed:false};
        if (p.strName === label) return {renamed:true};
        const defaults = [
            /^(Xbox (360 )?(Controller|手柄|控制器)|Studio 虚拟 Xbox)$/i,
            /^(PS4 (Controller|手柄|控制器)|DualShock 4|Wireless Controller|Studio 虚拟 PS4)$/i,
            /^((Nintendo )?Switch (2 )?Pro (Controller|手柄|控制器)|Studio 虚拟 NS)$/i,
            /^(DualSense( Wireless)?( Controller| 手柄| 控制器)?|PS5 (Controller|手柄|控制器)|Wireless Controller)$/i,
            /^(DualSense Edge( Wireless)?( Controller| 手柄| 控制器)?|PS5 Edge (Controller|手柄|控制器)|Wireless Controller)$/i
        ];
        if (!p.strName) return {renamed:false};
        if (!defaults[mode].test(p.strName.trim())) return {renamed:false,custom:true};
        const index = p.nControllerIndex, serial = p.strSerialNumber;
        await input.SetControllerName(index,label);
        const check = candidate();
        return {renamed:check?.nControllerIndex === index && check.strSerialNumber === serial && check.strName === label};
    }
    const locate = () => {
        const pads = Array.from(store.GetControllers?.() ?? store.m_controllerList ?? []);
        if (target !== null) {
            const profile = Number.isInteger(target) && profiles[target];
            if (!profile) return;
            const matches = pads.filter(c => !c.bRemoteDevice && c.unVendorID === profile[0] &&
                c.unProductID === profile[1] && profile[2].includes(serialOf(c)));
            return matches.length === 1 ? matches[0] : undefined;
        }
        const physical = pads.filter(c => !c.bRemoteDevice && Number.isInteger(c.nControllerIndex) && c.nControllerIndex >= 0 &&
            !virtual.includes(serialOf(c)) &&
            !String(c.strName ?? "").startsWith("Studio Virtual "));
        return physical.find(c => c.nControllerIndex === window.SteamUIStore?.MostRecentlyActiveControllerIndex) ?? physical[0];
    };
    const pad = locate();
    const editor = window.controllerConfiguratorStore;
    const editing = () => String(editor?.EditingConfigurationAppId) === String(app) &&
        String(editor.EditingConfigurationControllerIndex) === String(i);
    const unsaved = () => editor.BIsPreviewing ||
        (Number.isInteger(editor.m_nEditNumber) && Number.isInteger(editor.m_nLastSavedEditNumber) &&
            editor.m_nEditNumber !== editor.m_nLastSavedEditNumber);
    if (choice?.openEditor) {
        const apps = window.SteamClient.Apps;
        if (typeof apps?.ShowControllerConfigurator !== "function") return {requested:false};
        const valid = Number.isInteger(pad?.nControllerIndex) && pad.nControllerIndex >= 0;
        const same = String(editor?.EditingConfigurationAppId) === String(app) &&
            valid && editor?.EditingConfigurationControllerIndex === pad.nControllerIndex;
        if (editor && !same && (unsaved() || editor.IsUpdatingEditingConfiguration))
            return {editorBusy:true};
        const targeted = valid && (same || typeof editor?.EnsureEditingConfiguration === "function");
        if (targeted && !same) await editor.EnsureEditingConfiguration(app, pad.nControllerIndex);
        const result = await apps.ShowControllerConfigurator(app);
        return {requested:result !== false, targeted};
    }
    const missing = () => target === null ? {connected:false} : {connected:false,virtualMissing:true};
    if (!pad || !Number.isInteger(pad.nControllerIndex) || pad.nControllerIndex < 0)
        return target !== null && choice?.stem ? {...missing(),notEnumerated:true} : missing();
    const i = pad.nControllerIndex;
    const serial = serialOf(pad);
    const identity = c => JSON.stringify([c.nControllerIndex,serialOf(c),c.unVendorID,c.unProductID,c.eControllerType]);
    const pinned = identity(pad);
    const present = () => {
        const current = locate();
        return !!current && identity(current) === pinned;
    };
    const read = () => input.GetConfigForAppAndController(app,i);
    if (choice?.startupProbe) {
        const config = await read();
        return {connected:present() && config?.bConfigurationEnabled === true && config?.bSelected === true};
    }
    // Evict only this device's stale UI entry. Steam's global invalidation
    // stops editing every controller, including unrelated games.
    const invalidate = () => editor?.m_mapCurrentSelectedConfigs?.get?.(i)?.delete?.(app);
    if (choice?.gameInput || choice?.requireGameInput) {
        const apps = window.SteamClient.Apps;
        if (typeof apps?.RegisterForAppDetails === "function") {
            subscription = apps.RegisterForAppDetails(app, d => {
                if (d?.unAppID === app) details = d;
            });
            for (let n=0; n<6 && !details; ++n) await pause();
        }
        const prior = preference();
        if (!present()) return missing();
        if (choice.gameInput) {
            if (![0,1,2].includes(prior)) return {ok:false};
            const set = async value => {
                if (typeof apps?.SetThirdPartyControllerConfiguration !== "function") return false;
                await apps.SetThirdPartyControllerConfiguration(app,value);
                for (let n=0; n<8; ++n) {
                    if (preference() === value) return true;
                    await pause();
                }
                return preference() === value;
            };
            if (prior !== 2 && !await set(2)) return {ok:false};
            for (let n=0; n<8; ++n) {
                if (!present()) return missing();
                let cfg;
                try { cfg=await read(); } catch { /* wait for Steam enumeration */ }
                if (!present()) return missing();
                if (preference() !== 2) return {ok:false};
                if (cfg?.bConfigurationEnabled === true) {
                    invalidate();
                    return {ok:true,prior,physical:pinned,index:i};
                }
                // Like the native toggle, re-evaluate the default only if the
                // explicit override disagrees with this local physical device.
                if (n===2 && cfg?.bConfigurationEnabled === false && prior===2) {
                    if (editing() && (unsaved() || editor.IsUpdatingEditingConfiguration))
                        return {ok:false,editorBusy:true};
                    try {
                        if (await set(1) && present()) await read();
                    } catch { /* restore our override even on a failed query */ }
                    finally {
                        if (preference() !== 0) await set(2);
                    }
                    if (preference() !== 2) return {ok:false};
                }
                await pause();
            }
            return {...disabled,ok:false};
        }
        if (prior !== 2 || (choice.physical && choice.physical !== pinned)) return disabled;
    }
    if (!choice) {
        const url = (await read())?.URL ?? "";
        return present() ? {connected:true, url} : missing();
    }

    // A first selection can have no Steam configset entry yet. Let Steam create it.
    let cfg;
    try { cfg = await read(); } catch { /* a missing current layout is not a failed selection */ }
    if (!present()) return missing();
    // Steam localizes GetControllerTypeStringByIndex for display. Autosaves use
    // the underlying controller_* token, even when the UI is in another language.
    const raw = pad.eControllerType == null ? null : store.GetControllerTypeString?.(pad.eControllerType);
    const type = String(raw || store.GetControllerTypeStringByIndex?.(i) || "").trim().toLowerCase();
    const stem = choice.stem.toLowerCase();
    const byType = type.startsWith("controller_") && stem === type;
    const selection = target !== null || stem === serial ? 1 : byType ? 0 : cfg?.eSelectionType === 1 ? 1 : 0;
    const url = stem === serial || byType ? choice.local : choice.cloud;
    const normalize = value => String(value ?? "").replaceAll("\\","/").toLowerCase();
    const matches = value => {
        const expected = normalize(url);
        const same = s => s === expected || (expected.startsWith("usercloud://") && s === expected + ".vdf");
        if (same(normalize(value))) return true;
        try { return same(normalize(decodeURIComponent(value))); } catch { return false; }
    };
    // ClearSelectedConfigCache stops editing for every controller, even when
    // given one app. Native selection reads don't need that UI cache flushed.
    const wait = ms => new Promise(resolve => setTimeout(resolve,ms));
    if (editing() && (unsaved() || editor.IsUpdatingEditingConfiguration))
        return {connected:true, applied:false, editorBusy:true};
    if (choice.requireGameInput && (preference() !== 2 || cfg?.bConfigurationEnabled !== true))
        return disabled;
    const result = await input.SetSelectedConfigForApp(app,i,url,true,selection);
    if (result === false) return {connected:true, applied:false, rejected:true};
    // SetSelectedConfigForApp may acknowledge before the active controller actually changes.
    for (const ms of [100, 200, 300, 450, 550]) {
        await wait(ms);
        if (!present()) return missing();
        let current;
        try { current = await read(); } catch { continue; }
        if (!present()) return missing();
        if (!matches(current?.URL)) continue;
        if (current.bSelected !== true) continue;
        if (current.bConfigurationEnabled === false || (choice.requireGameInput && (preference() !== 2 || current.bConfigurationEnabled !== true)))
            return {connected:true, applied:false, disabled:true};

        // Mirror Steam's SetActiveConfigForApp refresh only for the selected
        // device and game. A matching URL alone cannot detect a stale same-file edit.
        if (target !== null && (current.eSelectionType !== 1 || current.bConfigurationEnabled !== true))
            continue;
        // The Steam UI keeps a second selection per controller and app. A
        // successful native write does not evict this entry for virtual pads.
        if (target !== null || choice.requireGameInput) {
            invalidate();
            if (typeof editor?.GetActiveConfigForApp === "function") {
                let shown;
                try { shown = await editor.GetActiveConfigForApp(app,i); } catch { continue; }
                if (!present()) return missing();
                if (!matches(shown?.URL) || shown.bSelected !== true ||
                    shown.bConfigurationEnabled !== true || (target !== null && shown.eSelectionType !== 1))
                    continue;
            }
        }
        const selected = {connected:true, applied:true, verified:true, index:i, selectedURL:url, selected:true, expected:choice.modes?.length??0};
        if (!editing() || typeof editor.ReloadEditingConfiguration !== "function") return selected;
        const failed = {connected:true, applied:false, reloadFailed:true};
        if (unsaved()) return {connected:true, applied:false, editorBusy:true};
        try {
            if (!editor.IsUpdatingEditingConfiguration) await editor.ReloadEditingConfiguration();
            for (let n = 0; n < 5 && editing() && editor.IsUpdatingEditingConfiguration; ++n)
                await wait(80);
        } catch { return failed; }
        if (!present()) return missing();
        if (!editing()) return selected;
        if (unsaved()) return {connected:true, applied:false, editorBusy:true};
        if (editor.IsUpdatingEditingConfiguration || editor.BEditingConfigurationLoadFailed) return failed;
        const loaded = editor.EditingConfiguration;
        if (target !== null && ((loaded?.url && !matches(loaded.url)) ||
            (loaded?.selection_type != null && loaded.selection_type !== 1))) return failed;
        const sets = loaded?.sets;
        if (!Array.isArray(sets)) return selected;
        let checked = 0;
        for (const [id,source,mode,shifted] of choice.modes ?? []) {
            const set = sets.find(s => String(s.key || "0") === String(id));
            if (!Array.isArray(set?.source_bindings)) continue;
            const group = set.source_bindings.find(s => s.key === source)?.active_group;
            const actual = shifted ? group?.mode_shift_source_group : group;
            if (actual?.mode !== mode && !(mode === 20 && (!actual || actual.mode === 0)))
                return {connected:true, applied:false, modeMismatch:true};
            ++checked;
        }
        return {...selected, checked};
    }
    return {connected:true, applied:false, verified:false};
    } finally { subscription?.unregister(); }
}
