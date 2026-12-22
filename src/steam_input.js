async (app, choice) => {
    const input = window.SteamClient?.Input;
    if (!input || !window.ControllerStore) throw Error("Steam Input");
    const store = window.ControllerStore;
    const virtual = ["020bf619a500", "viiperns2pro", "45e-28e-9e782ab"];
    if (Number.isInteger(choice?.rename)) {
        const [vid, pid, serial, name, label] = [
            [0x045e,0x028e,"45e-28e-9e782ab","Xbox 360 Controller","Studio Virtual Xbox"],
            [0x054c,0x09cc,"020bf619a500","PS4 Controller","Studio Virtual PS4"],
            [0x057e,0x2069,"viiperns2pro","Nintendo Switch Pro Controller","Studio Virtual NS"]
        ][choice.rename];
        const same = Array.from(store.GetControllers?.() ?? []).filter(p => p.unVendorID === vid && p.unProductID === pid);
        const matches = same.filter(p => !p.bRemoteDevice && String(p.strSerialNumber ?? "").toLowerCase() === serial);
        if (matches.length !== 1 || (choice.rename === 0 && same.length !== 1)) return {renamed:false};
        const p = matches[0];
        if (p.strName !== name && !(choice.rename === 1 && p.strName === "Studio 虚拟 PS4")) return {renamed:false};
        input.SetControllerName(p.nControllerIndex,label);
        return {renamed:true};
    }
    const pads = (store.GetControllers?.() ?? store.m_controllerList ?? []).filter(
        c => !virtual.includes(String(c.strSerialNumber ?? "").toLowerCase()) &&
             !String(c.strName ?? "").startsWith("Studio Virtual ")
    );
    const pad = pads.find(c => c.nControllerIndex === window.SteamUIStore?.MostRecentlyActiveControllerIndex) ?? pads[0];
    if (!pad || !(pad.nControllerIndex >= 0)) return {connected:false};
    const i = pad.nControllerIndex;
    const cfg = await input.GetConfigForAppAndController(app,i);
    if (!choice) return {connected:true, url:cfg?.URL ?? ""};
    const serial = String(pad.strSerialNumber ?? "").trim().toLowerCase();
    const type = String(store.GetControllerTypeStringByIndex?.(i) ?? "").toLowerCase();
    const stem = choice.stem.toLowerCase();
    const selection = stem === serial ? 1 : stem === type ? 0 : cfg?.eSelectionType ?? 0;
    const url = stem === serial || stem === type ? choice.local : choice.cloud;
    window.controllerConfiguratorStore?.ClearSelectedConfigCache?.(app);
    const result=await input.SetSelectedConfigForApp(app,i,url,true,selection);
    return {connected:true, applied:result!==false};
}
