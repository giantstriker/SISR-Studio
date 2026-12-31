async (app, choice, target = null, xboxRelay = null, selected = null) => {
    // Old queued requests must never open a window or turn into a configuration write.
    if (choice?.openEditor) return {requested:false, applied:false};
    const input = window.SteamClient?.Input;
    const store = window.ControllerStore;
    let subscription, details;
    const disabled = {connected:true, applied:false, disabled:true};
    const preference = () => (subscription ? details : window.appDetailsStore?.GetAppDetails(app))?.eEnableThirdPartyControllerConfiguration;
    const pause = () => new Promise(resolve => setTimeout(resolve,80));
    try {
    if (choice?.gameInput || choice?.requireGameInput || choice?.gameOverride !== undefined) {
        if (target !== null || !Number.isInteger(app) || app <= 0 || app >= 0x80000000 ||
            [769,241100,250820,413080,413090,443510,588460].includes(app))
            return {ok:false,disabled:true};
    }
    // A native app preference is independent of the selected controller,
    // the active editor and the game's running state. Use fresh app details
    // for a conditional update, including when restoring after game exit.
    if (choice?.gameOverride !== undefined) {
        const apps = window.SteamClient?.Apps;
        const write = choice.gameOverride === "set";
        const valid = value => [0,1,2].includes(value);
        if (!apps || (!write && choice.gameOverride !== "read") ||
            (write && (!valid(choice.expected) || !valid(choice.value) ||
                typeof apps.SetThirdPartyControllerConfiguration !== "function"))) return {ok:false};
        const listen = typeof apps.RegisterForAppDetails === "function";
        if (listen) {
            subscription = apps.RegisterForAppDetails(app, d => {
                if (d?.unAppID === app) details = d;
            });
        }
        const get = () => {
            const d = listen ? details : window.appDetailsStore?.GetAppDetails(app);
            if (d?.unAppID === app) return d.eEnableThirdPartyControllerConfiguration;
        };
        for (let n=0; n<8 && !valid(get()); ++n) await pause();
        const prior = get();
        if (!valid(prior)) return {ok:false};
        if (!write) return {ok:true,app,value:prior};
        if (prior !== choice.expected) return {ok:false,app,changed:true,prior};
        if (prior === choice.value) return {ok:true,app,prior,value:prior};
        await apps.SetThirdPartyControllerConfiguration(app,choice.value);
        for (let n=0; n<=14; ++n) {
            const value = get();
            if (value === choice.value) {
                // Steam's general cache clear also closes unrelated editors.
                window.controllerConfiguratorStore?.m_mapCurrentSelectedConfigs?.forEach?.(entries => entries?.delete?.(app));
                return {ok:true,app,prior,value};
            }
            if (valid(value) && value !== prior) return {ok:false,app,changed:true,prior};
            if (n<14) await pause();
        }
        return {ok:false,app,prior};
    }
    const incompatible = api => ({connected:false, applied:false, incompatible:api});
    if (!input || !store) return incompatible("SteamClient.Input / ControllerStore");
    if (!choice?.gate && typeof store.GetControllers !== "function" && !store.m_controllerList)
        return incompatible("ControllerStore.GetControllers");
    const controllers = () => Array.from((typeof store.GetControllers === "function"
        ? store.GetControllers() : null) ?? store.m_controllerList ?? []);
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
        [0x054c, 0x0df2, ["dsea5fe9ccf9200","a5fe9ccf9200","0092cf9cfea5","e55e01gtd1190a500","e55e00gtd1190a500"]],
        [0x057e, 0x2009, ["viiperns1pro01", "viiperns1pro"]]
    ];
    const virtual = profiles.flatMap(p => p[2]);
    const serialOf = c => {
        let s = String(c.strSerialNumber ?? "").trim().toLowerCase();
        if (/^(?:[a-f0-9]{2}[:-]){5}[a-f0-9]{2}$/.test(s)) s = s.replace(/[:-]/g,"");
        if (/^viiper-ns2pro-0[0-9a-f]$/.test(s)) return "viiperns2pro";
        if (/^viiper-?ns1pro-?0?[0-9a-f]?$/.test(s)) return "viiperns1pro01";
        if (/^1111020bf619a50[0-9a-f]$/.test(s)) return "1111020bf619a500";
        if (/^020bf619a50[0-9a-f]$/.test(s)) return "020bf619a500";
        if (/^(?:ds)?a5fa9ccf920[0-9a-f]$/.test(s)) return "a5fa9ccf9200";
        if (/^0[0-9a-f]92cf9cfaa5$/.test(s)) return "0092cf9cfaa5";
        if (/^e5570[01]gtd1190a50[0-9a-f]$/.test(s)) return "e55701gtd1190a500";
        if (/^(?:dse)?a5fe9ccf920[0-9a-f]$/.test(s)) return "a5fe9ccf9200";
        if (/^0[0-9a-f]92cf9cfea5$/.test(s)) return "0092cf9cfea5";
        if (/^e55e0[01]gtd1190a50[0-9a-f]$/.test(s)) return "e55e01gtd1190a500";
        return s;
    };
    // Profile aliases identify a model, not an individual hot-plug generation.
    const identity = c => JSON.stringify([c.nControllerIndex,
        String(c.strSerialNumber ?? "").trim().toLowerCase(),c.unVendorID,c.unProductID,c.eControllerType]);
    const localPad = c => !c.bRemoteDevice && Number.isInteger(c.nControllerIndex) && c.nControllerIndex >= 0;
    // Steam reports a first-generation receiver slot as Gordon (0x1102),
    // even when the Windows USB receiver itself is 0x1142.
    const gordon = c => localPad(c) && c.unVendorID === 0x28de &&
        [0x1102, 0x1142].includes(c.unProductID) && c.eControllerType === 2;
    const localXbox = c => localPad(c) && c.unVendorID === 0x045e && c.unProductID === 0x028e;
    const xboxAlias = c => localXbox(c) && /^(?:45e-28e-[0-9a-f]{1,8}|296013f)$/.test(serialOf(c));
    if (choice?.snapshotXbox) {
        const pads = controllers().filter(localXbox);
        // No visible controller with an unrecognized identity may participate
        // in a before/after comparison. Explicit relay serials need no hint.
        return pads.every(xboxAlias) ? {xbox:pads.map(identity)} : {xbox:null};
    }
    const isSourceBridge = c => {
        if (typeof xboxRelay === "string" && xboxAlias(c) && identity(c) === xboxRelay) return true;
        const s = serialOf(c).replace(/[:-]/g, "");
        return s.includes("c1ea054cd4a1") || s.includes("a1d44c05eac1") || s.includes("gihsrcds4");
    };
    const waitingXbox = pads => xboxRelay !== null && !pads.some(c => localXbox(c) && isSourceBridge(c));
    const isVirtualPad = c => !isSourceBridge(c) && (
        virtual.includes(serialOf(c)) ||
        String(c.strName ?? "").startsWith("Studio Virtual ") ||
        String(c.strName ?? "").toLowerCase().startsWith("viiper ")
    );
    if (Number.isInteger(choice?.rename)) {
        const mode = choice.rename;
        const profile = profiles[mode];
        if (!profile) return {renamed:false};
        const label = ["Studio Virtual Xbox","Studio Virtual PS4","Studio Virtual NS","Studio Virtual DualSense","Studio Virtual DualSense Edge","Studio Virtual NS Pro"][mode];
        const candidate = () => {
            if (mode === 0 && xboxRelay !== null) return;
            const same = controllers()
                .filter(p => !p.bRemoteDevice && !isSourceBridge(p) && p.unVendorID === profile[0] && p.unProductID === profile[1]);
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
            /^(DualSense Edge( Wireless)?( Controller| 手柄| 控制器)?|PS5 Edge (Controller|手柄|控制器)|Wireless Controller)$/i,
            /^((Nintendo )?Switch Pro (Controller|手柄|控制器)|Pro Controller|Studio 虚拟 NS)$/i
        ];
        if (!p.strName) return {renamed:false};
        if (!defaults[mode].test(p.strName.trim())) return {renamed:false,custom:true};
        const index = p.nControllerIndex, serial = p.strSerialNumber;
        await input.SetControllerName(index,label);
        const check = candidate();
        return {renamed:check?.nControllerIndex === index && check.strSerialNumber === serial && check.strName === label};
    }
    // Selected direct controllers are physical sources, never output devices.
    // The HID instance token is opaque: it is NOT a Steam serial or a slot.
    const direct = selected !== null;
    const canonical = s => {
        const raw = String(s ?? "").trim().toLowerCase();
        return /^(?:[a-f0-9]{2}[:-]){5}[a-f0-9]{2}$/.test(raw) ? raw.replace(/[:-]/g, "") : raw;
    };
    const selectedPad = list => {
        if (!direct || !Number.isInteger(selected.vid) || !Number.isInteger(selected.pid) ||
            selected.vid <= 0 || selected.pid <= 0) return {};
        const serial = canonical(selected.serial);
        const ds4 = pid => pid === 0x05c4 || pid === 0x09cc;
        const matching = list.filter(c => localPad(c) && !isSourceBridge(c) && !isVirtualPad(c) &&
            c.unVendorID === selected.vid &&
            (c.unProductID === selected.pid || (gordon(c) && [0x1102,0x1142].includes(selected.pid)) ||
                (selected.vid === 0x054c && ds4(selected.pid) && ds4(c.unProductID))) &&
            (!serial || canonical(c.strSerialNumber) === serial));
        if (matching.length !== 1) return {ambiguous:matching.length > 1};
        const candidate = matching[0];
        // A device-scoped Steam selection still cannot isolate shared device
        // keys. Reject collisions with other models and virtual outputs too.
        const key = canonical(candidate.strSerialNumber);
        if (list.some(c => c !== candidate && (c.nControllerIndex === candidate.nControllerIndex ||
            canonical(c.strSerialNumber) === key))) return {ambiguous:true};
        return {pad:candidate};
    };
    const initial = direct ? selectedPad(controllers()) : {};
    const physicalMissing = () => ({connected:false, applied:false, physicalReady:false, released:false,
        ...(initial.ambiguous ? {ambiguousPhysical:true} : {selectedMissing:true})});
    if (direct && !initial.pad && !choice?.checkEditor) return physicalMissing();
    const chosen = direct && initial.pad ? identity(initial.pad) : null;
    const currentPhysical = list => {
        const c = selectedPad(list).pad;
        return c && identity(c) === chosen ? c : undefined;
    };
    const selectedOnly = direct && target === null;
    if ((choice?.releasePhysical || choice?.checkPhysical) && !selectedOnly) return physicalMissing();
    const locate = (pads = controllers()) => {
        if (waitingXbox(pads) && (target === 0 || target === null)) return;
        if (target !== null) {
            const profile = Number.isInteger(target) && profiles[target];
            if (!profile) return;
            const matches = pads.filter(c => !c.bRemoteDevice && Number.isInteger(c.nControllerIndex) && c.nControllerIndex >= 0 &&
                !isSourceBridge(c) && c.unVendorID === profile[0] &&
                c.unProductID === profile[1] && profile[2].includes(serialOf(c)));
            return matches.length === 1 ? matches[0] : undefined;
        }
        if (selectedOnly) return currentPhysical(pads);
        const sourcePads = pads.filter(c => localPad(c) && isSourceBridge(c));
        if (sourcePads.length > 0) {
            return sourcePads.find(c => c.nControllerIndex === window.SteamUIStore?.MostRecentlyActiveControllerIndex) ?? sourcePads[0];
        }
        const physical = pads.filter(c => localPad(c) && !isVirtualPad(c));
        const knownTypes = [2, 30, 31, 32, 33, 34, 38, 39, 40, 42, 45, 48];
        return physical.find(c => c.nControllerIndex === window.SteamUIStore?.MostRecentlyActiveControllerIndex)
            ?? physical.find(c => knownTypes.includes(c.eControllerType))
            ?? physical[0];
    };
    const pad = locate();
    const i = pad?.nControllerIndex;
    const pinned = pad ? identity(pad) : null;
    const present = () => {
        const pads = controllers();
        const slot = pads.filter(c => c.nControllerIndex === i);
        return (!direct || !!currentPhysical(pads)) && slot.length === 1 && !slot[0].bRemoteDevice && identity(slot[0]) === pinned &&
            locate(pads)?.nControllerIndex === i;
    };
    const editor = window.controllerConfiguratorStore;
    // The editor can move between the source and virtual controller during a save.
    // Steam retains the last app ID after a desktop configurator closes.
    // Require positive window information before treating that ID as stale.
    const editing = () => {
        const cached = String(editor?.EditingConfigurationAppId) === String(app);
        const windows = window.SteamUIStore?.WindowStore;
        if (typeof windows?.GetControllerConfiguratorWindowFromAppID !== "function") return cached;
        try {
            if (windows.GetControllerConfiguratorWindowFromAppID(app)) return true;
            if (windows.GamepadUIMainWindowInstance || windows.VRGamepadUIMainWindowInstance ||
                windows.BHasOverlayWindowForApp?.(app)) return cached;
            return false;
        } catch { return true; }
    };
    const canDetectEditor = () => typeof window.SteamUIStore?.WindowStore?.GetControllerConfiguratorWindowFromAppID === "function"
        || (editor != null && "EditingConfigurationAppId" in editor);
    const blocked = () => editor !== window.controllerConfiguratorStore || editing() || !!editor?.IsUpdatingEditingConfiguration || unsaved();
    const busy = () => ({connected:true, applied:false, editorBusy:true});
    const previewing = () => typeof editor?.BIsPreviewing === "function"
        ? editor.BIsPreviewing() : Boolean(editor?.BIsPreviewing);
    const unsaved = () => previewing() ||
        (Number.isInteger(editor?.m_nEditNumber) && Number.isInteger(editor?.m_nLastSavedEditNumber) &&
            editor.m_nEditNumber !== editor.m_nLastSavedEditNumber);
    if (choice?.checkEditor) {
        if (!canDetectEditor()) return incompatible("controller editor state");
        return {editorBusy:blocked()};
    }
    const missing = () => target === null ? {connected:false} : {connected:false,virtualMissing:true};
    if (!pad || !Number.isInteger(pad.nControllerIndex) || pad.nControllerIndex < 0)
        return target !== null && choice?.stem ? {...missing(),notEnumerated:true} : missing();
    const serial = serialOf(pad);
    const controllerType = () => {
        if (direct && gordon(pad)) return "controller_steamcontroller_gordon";
        const raw = pad.eControllerType == null ? null : store.GetControllerTypeString?.(pad.eControllerType);
        return String(raw || store.GetControllerTypeStringByIndex?.(i) || "").trim().toLowerCase();
    };
    if (choice?.checkPhysical) {
        if (blocked() || !canDetectEditor()) return busy();
        return present() ? {connected:true,physicalReady:true,controllerType:controllerType()} : physicalMissing();
    }
    if (typeof input.GetConfigForAppAndController !== "function")
        return incompatible("GetConfigForAppAndController");
    if ((choice?.stem || choice?.releasePhysical) && typeof input.SetSelectedConfigForApp !== "function")
        return incompatible("SetSelectedConfigForApp");
    const read = () => input.GetConfigForAppAndController(app,i);
    // A new controller can have no config yet. An unavailable or malformed
    // read is different: it must never authorize a replacement.
    const selectionURL = cfg => {
        if (cfg === null) return "";
        if (typeof cfg?.URL === "string") return cfg.URL;
        if (cfg?.URL == null && (cfg?.bSelected === false || cfg?.bConfigurationEnabled === false))
            return "";
    };
    const primaryChanged = () => ({connected:true, applied:false, verified:false, preferSteam:true});
    const primaryMatches = cfg => typeof choice.primaryGuard?.url === "string" &&
        choice.primaryGuard.identity === pinned && choice.primaryGuard.url === selectionURL(cfg);
    if (choice?.startupProbe) {
        const config = await read();
        return {connected:present() && config?.bConfigurationEnabled === true && config?.bSelected === true};
    }
    // Evict only this device's stale UI entry. Steam's global invalidation
    // stops editing every controller, including unrelated games.
    const invalidate = () => editor?.m_mapCurrentSelectedConfigs?.get?.(i)?.delete?.(app);
    if (choice?.protectEditor && !canDetectEditor())
        return incompatible("controller editor state");
    if (choice && blocked()) return busy();
    const normalize = value => String(value ?? "").replaceAll("\\","/").toLowerCase();
    const canonicalURL = url => {
        try { url = decodeURIComponent(url); } catch { /* keep raw Steam URL */ }
        return normalize(url).replace(/\.vdf$/,"");
    };
    const internalMirror = url => canonicalURL(url) === "usercloud://sisr studio/_studio_physical";
    const attachable = url => direct && (url === "" || canonicalURL(url) === "default://sisr studio" || internalMirror(url));
    // Retain Steam's original device URL only in this Steam UI session. A
    // subsequent native edit takes precedence over our last confirmed choice.
    const journal = Symbol.for("SISR.selectedPhysical.v1");
    const recordKey = JSON.stringify([app, selected?.token, canonical(pad.strSerialNumber),
        pad.unVendorID,pad.unProductID,pad.eControllerType]);
    if (choice?.releasePhysical) {
        if (!canDetectEditor() || blocked()) return busy();
        let before;
        try { before = await read(); } catch { return {released:false,unreadable:true}; }
        if (!present()) return physicalMissing();
        if (blocked()) return busy();
        const url = selectionURL(before);
        if (url === undefined) return {released:false,unreadable:true};
        const records = window[journal];
        const saved = records?.get(recordKey);
        const ours = saved && canonicalURL(saved.written) === canonicalURL(url);
        const legacy = choice.global === true && internalMirror(url);
        if ((!ours && !legacy) || before?.bConfigurationEnabled === false || before?.bSelected === false) {
            records?.delete(recordKey);
            return {released:true,unchanged:true};
        }
        const restore = (ours && saved.original) || (legacy ? "default://sisr studio" : "");
        if (!restore || internalMirror(restore)) return {released:false,noPriorSelection:true};
        invalidate();
        if (!present()) return physicalMissing();
        if (blocked() || !canDetectEditor()) return busy();
        // Never clear a controller type's selection or restore over a peer.
        if (await input.SetSelectedConfigForApp(app,i,restore,true,1) === false)
            return {released:false,rejected:true};
        for (let n=0; n<10; ++n) {
            await pause();
            if (!present()) return physicalMissing();
            if (blocked()) return busy();
            let now;
            try { now = await read(); } catch { continue; }
            if (!present()) return physicalMissing();
            if (blocked()) return busy();
            if (canonicalURL(now?.URL) !== canonicalURL(restore) || now?.eSelectionType !== 1 ||
                now.bSelected !== true || now.bConfigurationEnabled !== true) continue;
            invalidate();
            records?.delete(recordKey);
            return {released:true,verified:true};
        }
        return {released:false,verified:false};
    }
    if (choice?.gameInput || choice?.requireGameInput) {
        const apps = window.SteamClient.Apps;
        if (typeof apps?.RegisterForAppDetails === "function") {
            subscription = apps.RegisterForAppDetails(app, d => {
                if (d?.unAppID === app) details = d;
            });
            for (let n=0; n<6 && !details; ++n) await pause();
        }
        const prior = preference();
        if (blocked()) return busy();
        if (!present()) return missing();
        if (choice.gameInput) {
            if (![0,1,2].includes(prior)) return {ok:false};
            if (choice.primaryGuard !== undefined) {
                let current;
                try { current = await read(); } catch { return primaryChanged(); }
                if (blocked()) return busy();
                if (!present() || !primaryMatches(current) || preference() !== prior) return primaryChanged();
            }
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
                if (blocked()) return busy();
                if (cfg?.bConfigurationEnabled === true) {
                    invalidate();
                    return {ok:true,prior,physical:pinned,index:i};
                }
                // Like the native toggle, re-evaluate the default only if the
                // explicit override disagrees with this local physical device.
                if (n===2 && cfg?.bConfigurationEnabled === false && prior===2) {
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
    const mirrorChanged = () => ({connected:true, applied:false, mirrorChanged:true});
    const uniqueRelay = () => {
        const pads = controllers().filter(localPad);
        if (selectedOnly) return choice?.relayModel == null && present();
        const peers = pads.filter(isSourceBridge);
        // A recent button press is insufficient to identify the destination
        // of an automatic mirror when several physical pads are connected.
        if (choice?.relayModel == null) {
            const candidates = peers.length ? peers : pads.filter(c => !isVirtualPad(c));
            return candidates.length === 1 && identity(candidates[0]) === pinned;
        }
        const profile = Number.isInteger(choice.relayModel) && profiles[choice.relayModel];
        return !!profile && peers.length === 1 && identity(peers[0]) === pinned &&
            peers[0].unVendorID === profile[0] && peers[0].unProductID === profile[1];
    };
    // A private key returns false. A shared key needs the exact other owner.
    // Null is ambiguous and must never authorize a private mirror.
    const xboxPeer = (source, pads = controllers()) => {
        if (!localXbox(source) || !isSourceBridge(source) || !xboxAlias(source)) return false;
        const same = pads.filter(c => localXbox(c) && serialOf(c) === serialOf(source));
        if (!same.some(c => identity(c) === identity(source))) return null;
        if (same.length === 1) return false;
        const peer = same.find(c => !isSourceBridge(c) && c.nControllerIndex !== source.nControllerIndex &&
            profiles[0][2].includes(serialOf(c)));
        return same.length === 2 && peer ? identity(peer) : null;
    };
    const mirrorSelection = (identity, url, peer) => peer ? {identity,url,sharedXboxPeer:peer} : {identity,url};
    if (choice?.inspectMirror) {
        if (!uniqueRelay()) return mirrorChanged();
        const peer = xboxPeer(pad);
        if (peer === null) return mirrorChanged();
        let current;
        try { current = await read(); } catch { return mirrorChanged(); }
        if (blocked() || !canDetectEditor()) return busy();
        if (!present() || !uniqueRelay()) return mirrorChanged();
        if (choice.gordonDesktop && (app !== 413080 || !selectedOnly || !gordon(pad) ||
            current?.bConfigurationEnabled === false)) return disabled;
        const url = selectionURL(current);
        if (url === undefined || peer !== xboxPeer(pad)) return mirrorChanged();
        return {connected:true, mirrorGuard:mirrorSelection(pinned,url,peer), sharedXbox:!!peer,
            ...(selectedOnly ? {controllerType:controllerType(),selectedPhysical:attachable(url)} : {}),
            ...(gordon(pad) ? {gordon:true} : {})};
    }
    if (!choice) {
        const url = selectionURL(await read());
        const primaryGuard = url === undefined ? null : {identity:pinned,url};
        let sourceUrl = "", mirrorGuard, gordonDefault = false;
        if (target !== null) {
            const pads = controllers();
            const relay = list => {
                if (direct) {
                    const c = currentPhysical(list);
                    return c && c.nControllerIndex !== i ? [c] : [];
                }
                const peers = list.filter(c => localPad(c) && c.nControllerIndex !== i && isSourceBridge(c));
                if (peers.length) return peers;
                const devices = list.filter(c => localPad(c) && c.nControllerIndex !== i && !isVirtualPad(c));
                return devices.length === 1 && gordon(devices[0]) ? devices : [];
            };
            const sources = relay(pads);
            // A failed or ambiguous relay read must not be confused with an empty URL.
            if (sources.length > 0) mirrorGuard = null;
            if (sources.length === 1) {
                const src = sources[0], key = identity(src), peer = xboxPeer(src,pads);
                try {
                    const candidate = await input.GetConfigForAppAndController(app, src.nControllerIndex);
                    const now = controllers(), fresh = relay(now);
                    if (peer !== null && fresh.length === 1 && identity(fresh[0]) === key &&
                        xboxPeer(fresh[0],now) === peer) {
                        const selected = selectionURL(candidate);
                        if (selected !== undefined) {
                            sourceUrl = selected;
                            gordonDefault = gordon(src) && (selected === "" ||
                                selected.toLowerCase() === "default://sisr studio");
                            mirrorGuard = mirrorSelection(key,sourceUrl,peer);
                        }
                    }
                } catch { /* relay detached mid-read */ }
            }
        }
        const editorBusy = blocked();
        return present() ? {connected:true, url:url ?? "", sourceUrl,
            ...(direct && mirrorGuard && attachable(sourceUrl) ? {selectedPhysical:true} : {}),
            ...(gordonDefault ? {gordonDefault:true} : {}), editorBusy, editorKnown:canDetectEditor(), primaryGuard, mirrorGuard} : missing();
    }

    // A first selection can have no Steam configset entry yet. Let Steam create it.
    let cfg;
    try { cfg = await read(); } catch {
        if (choice.mirrorGuard) return mirrorChanged();
        if (choice.primaryGuard !== undefined) return primaryChanged();
        // First-time, unguarded selections can have no current configset entry.
    }
    if (!present()) return missing();
    if (choice.gordonDesktop && (app !== 413080 || !selectedOnly || !gordon(pad) ||
        !choice.physicalMirror || !choice.mirrorGuard || cfg?.bConfigurationEnabled === false ||
        choice.cloud !== "usercloud://413080/_studio_gordon_empty")) return disabled;
    if (choice.primaryGuard !== undefined && !primaryMatches(cfg)) return primaryChanged();
    if (choice.mirrorGuard && (!uniqueRelay() || choice.mirrorGuard.identity !== pinned ||
        choice.mirrorGuard.url !== selectionURL(cfg))) return mirrorChanged();
    // Steam localizes GetControllerTypeStringByIndex for display. Autosaves use
    // the underlying controller_* token, even when the UI is in another language.
    const type = controllerType();
    const vdfType = String(choice.controllerType ?? "").trim().toLowerCase();
    const normType = t => {
        if (t === "controller_xboxone" || t === "controller_xbox360" || t === "controller_xboxone_elite" || t === "controller_xboxelite" || t === "controller_generic") return "controller_xbox360";
        if (t === "controller_ps5_edge" || t === "controller_ps5") return "controller_ps5";
        if (t === "controller_switch_pro" || t === "controller_switch2_pro") return "controller_switch2_pro";
        return t;
    };
    if (vdfType.startsWith("controller_") && type.startsWith("controller_") && normType(vdfType) !== normType(type))
        return {connected:true, applied:false, controllerTypeMismatch:true, vdfType, targetType:type};
    const stem = choice.stem.toLowerCase();
    const byType = type.startsWith("controller_") && normType(stem) === normType(type);
    // Identical Steam-generated Xbox serials share a persisted device
    // selection. Never publish an internal mirror to this shared key.
    const isMirror = choice.physicalMirror === true;
    const shared = isMirror && choice.sharedXbox === true;
    const sameRelay = () => {
        if (!isMirror) return true;
        const peer = xboxPeer(pad);
        return uniqueRelay() && peer !== null && shared === !!peer &&
            peer === (choice.mirrorGuard?.sharedXboxPeer ?? false);
    };
    if (!sameRelay() || (shared && (choice.relayModel !== 0 || !choice.mirrorGuard ||
        /^_studio_(?:physical|virtual)(?:_\d{10}_\d+)?$/.test(stem)))) return mirrorChanged();
    // A verified relay or explicitly selected physical pad owns only its
    // device override. Never let a switch alter a controller-type default.
    const byDevice = selectedOnly || (isMirror ? choice.relayModel != null : target !== null || stem === serial);
    const selection = byDevice ? 1 : !isMirror && byType ? 0 : cfg?.eSelectionType === 1 ? 1 : 0;
    const url = (!isMirror || shared) && (stem === serial || byType) ? choice.local : choice.cloud;
    const matches = value => {
        const expected = normalize(url);
        const same = s => s === expected || (expected.startsWith("usercloud://") && s === expected + ".vdf");
        if (same(normalize(value))) return true;
        try { return same(normalize(decodeURIComponent(value))); } catch { return false; }
    };
    // ClearSelectedConfigCache stops editing for every controller, even when
    // given one app. Native selection reads don't need that UI cache flushed.
    const wait = ms => new Promise(resolve => setTimeout(resolve,ms));
    if (blocked()) return busy();
    if (choice.requireGameInput && (preference() !== 2 || cfg?.bConfigurationEnabled !== true))
        return disabled;
    // Never clear a native selection. An editor, disconnect or rejected write
    // could otherwise leave the controller with no layout to fall back to.
    invalidate();
    if (!present()) return missing();
    if (blocked()) return busy();
    if (choice.protectEditor && !canDetectEditor()) return incompatible("controller editor state");
    if (!sameRelay()) return mirrorChanged();
    if (selectedOnly && (!canDetectEditor() || selectionURL(cfg) === undefined ||
        (isMirror ? !choice.mirrorGuard : !choice.primaryGuard))) return mirrorChanged();
    // Steam may mutate the object returned by the original read in place.
    const previous = selectedOnly ? selectionURL(cfg) : null;
    const result = await input.SetSelectedConfigForApp(app,i,url,true,selection);
    if (result === false) return {connected:true, applied:false, rejected:true};
    if (selectedOnly) {
        const records = window[journal] ??= new Map();
        const old = records.get(recordKey);
        const original = old && canonicalURL(old.written) === canonicalURL(previous)
            ? old.original : internalMirror(previous) ? "" : previous;
        records.set(recordKey,{original,written:url});
    }
    // The Rust bridge submits any explicit physical mirror separately.
    // SetSelectedConfigForApp may acknowledge before the active controller actually changes.
    let last;
    for (const ms of [80, 150, 220, 300, 400]) {
        await wait(ms);
        if (blocked()) return busy();
        if (!present()) return missing();
        let current;
        try { current = await read(); } catch { continue; }
        last = current;
        if (!present()) return missing();
        if (!matches(current?.URL)) continue;
        if (current.bSelected !== true) continue;
        if (current.bConfigurationEnabled === false || (choice.requireGameInput && (preference() !== 2 || current.bConfigurationEnabled !== true)))
            return {connected:true, applied:false, disabled:true};

        // Mirror Steam's SetActiveConfigForApp refresh only for the selected
        // device and game. A matching URL alone cannot detect a stale same-file edit.
        if ((direct || target !== null || isMirror) &&
            (current.eSelectionType !== selection || current.bConfigurationEnabled !== true))
            continue;
        // The Steam UI keeps a second selection per controller and app. A
        // successful native write does not evict this entry for virtual pads.
        if (target !== null || isMirror || choice.requireGameInput) {
            if (blocked()) return busy();
            invalidate();
            if (typeof editor?.GetActiveConfigForApp === "function") {
                let shown;
                try { shown = await editor.GetActiveConfigForApp(app,i); } catch { continue; }
                if (!present()) return missing();
                if (!matches(shown?.URL) || shown.bSelected !== true ||
                    shown.bConfigurationEnabled !== true ||
                    ((direct || target !== null || isMirror) && shown.eSelectionType !== selection))
                    continue;
            }
        }
        // Keep verified for existing callers. Steam reported selection, not
        // the command bytes for each binding in the selected file.
        if (!sameRelay()) return mirrorChanged();
        const selected = {connected:true, applied:true, verified:true,
            selectionVerified:true, bindingsVerified:false, index:i, selectedURL:url,
            selected:true, expected:choice.modes?.length??0};
        // Never refresh Steam's live draft, including when it opened mid-request.
        return blocked() ? busy() : selected;
    }
    return {
        connected:true, applied:false, verified:false,
        expectedURL: url,
        actualURL: last?.URL ?? null,
        actualSelected: last?.bSelected ?? null,
        actualEnabled: last?.bConfigurationEnabled ?? null,
        actualType: last?.eSelectionType ?? null,
    };
    } finally { subscription?.unregister(); }
}
