async ({owner, ids, name, aliases, exe, folder, previous}) => {
    const skipped = {skipped:true};
    const store = window.appStore;
    const apps = window.SteamClient?.Apps;
    const options = "--engine --studio-relay";
    const current = () => {
        // Do not send an account name to the debug transport. The OS-side
        // account and disk checks are independent of this change detector.
        const login = window.loginStore?.accountName;
        if (typeof login !== "string" || !login) return false;
        let hash = 2166136261;
        for (const c of login.toLowerCase()) hash = Math.imul(hash ^ c.charCodeAt(0),16777619);
        return (hash >>> 0) === owner && store?.m_bIsInitialized === true && window.appStore === store;
    };
    const normalize = s => String(s ?? "").trim().replace(/^"|"$/g,"").replace(/\//g,"\\").replace(/\\+$/,"").toLowerCase();
    const pause = () => new Promise(resolve => setTimeout(resolve,55));
    const match = (entry=previous?.id) => {
        const expected = new Set(ids);
        const names = new Set(aliases.map(s=>s.toLowerCase()));
        if (entry!==undefined) expected.add(entry);
        for (const app of store.m_mapApps.values()) {
            if (!app.BIsShortcut()) continue;
            const id=app.appid >>> 0;
            if (!expected.delete(id) || typeof app.display_name!=="string") return false;
            if (id===entry ? app.display_name!==name : names.has(app.display_name.toLowerCase())) return false;
        }
        return expected.size===0;
    };
    let sub, sent = false;
    try {
        if (!current() || !apps || !Array.isArray(ids) || !match() ||
            !/^[A-Za-z]:\\[^"\r\n]*\\?SISR Studio\.exe$/i.test(exe) ||
            normalize(exe) !== normalize(folder) + "\\sisr studio.exe" ||
            ["RegisterForAppDetails","SetShortcutExe","SetShortcutStartDir","SetShortcutLaunchOptions"].some(k=>typeof apps[k]!=="function"))
            return skipped;
        let id;
        if (previous) {
            id = previous.id;
            if (!ids.includes(id)) return skipped;
        } else {
            if (name!=="SISR Studio" || typeof apps.AddShortcut!=="function") return skipped;
            sent = true;
            // Client revisions disagree about optional argument positions.
            // Leave both empty, then use the named setters on the verified ID.
            const assigned = await apps.AddShortcut(name,exe,"","");
            if (!Number.isInteger(assigned) || assigned < -2147483648 || assigned>4294967295) return {ok:false};
            id = assigned >>> 0;
            if (ids.includes(id)) return {ok:false};
        }
        if (id < 0x80000000 || !current()) return {ok:false};
        let details;
        sub = apps.RegisterForAppDetails(id,d => { if ((d?.unAppID >>> 0) === id) details = d; });
        const row = () => store.m_mapApps.get(id);
        for (let i=0;i<14 && (!details?.strShortcutExe || !row());i++) await pause();
        const correct = () => current() && window.SteamClient?.Apps===apps &&
            row()?.BIsShortcut() === true && row().display_name===name && match(id);
        const target = previous?.exe ?? exe;
        if (!correct() || !details || normalize(details.strShortcutExe)!==normalize(target) ||
            (previous && (!match() || normalize(details.strShortcutStartDir)!==normalize(previous.folder) ||
                (details.strLaunchOptions ?? "")!==previous.args)) ||
            (!previous && (!["",options].includes(details.strLaunchOptions ?? "") ||
                !["",normalize(folder)].includes(normalize(details.strShortcutStartDir))))) return sent?{ok:false}:skipped;
        const initialDir=normalize(details.strShortcutStartDir);
        const initialArgs=details.strLaunchOptions ?? "";
        const unchanged=()=>correct() && [normalize(target),normalize(exe)].includes(normalize(details.strShortcutExe))
            && [initialDir,normalize(folder)].includes(normalize(details.strShortcutStartDir))
            && [initialArgs,options].includes(details.strLaunchOptions ?? "");
        const quoted = '"'+exe+'"';
        if (details.strShortcutExe!==quoted) {
            sent=true;
            await apps.SetShortcutExe(id,quoted);
        }
        if (!unchanged()) return {ok:false};
        if (normalize(details.strShortcutStartDir)!==normalize(folder)) {
            sent=true;
            await apps.SetShortcutStartDir(id,folder.replace(/\\+$/,"")+"\\");
        }
        if (!unchanged()) return {ok:false};
        if ((details.strLaunchOptions ?? "")!==options) {
            if ((details.strLaunchOptions ?? "")!==(previous?.args ?? "")) return {ok:false};
            sent=true;
            await apps.SetShortcutLaunchOptions(id,options);
        }
        return unchanged()?{ok:true,app:id}:{ok:false};
    } catch { return sent?{ok:false}:skipped; }
    finally { try {sub?.unregister();} catch {} }
}
