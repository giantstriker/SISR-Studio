// Keep this bridge independent of layout selection, game focus and Steam Input settings.
// A write is always conditional. The host verifies it with a separate read-only request.
async (expected = null, next = null) => {
    const api = window.SteamClient?.Console;
    if (typeof api?.ExecCommand !== 'function' || typeof api.RegisterForSpewOutput !== 'function')
        return {status: 'unsupported'};

    const interval = v => Number.isInteger(v) && v >= 0 && v <= 2147483647;
    const writing = expected !== null || next !== null;
    if (writing && (!interval(expected) || !interval(next) || (expected === 0) === (next === 0)))
        return {status: 'invalid'};

    let subscription, timer;
    const deadline = Date.now() + 1200;
    try {
        // Ignore command input, unrelated spew and ambiguous values. Never return console text.
        const current = await new Promise((resolve, reject) => {
            let reading = false;
            subscription = api.RegisterForSpewOutput(row => {
                if (!reading || row?.spew_type === 'input' || typeof row?.spew !== 'string') return;
                for (const line of row.spew.split(/\r?\n/)) {
                    const match = /^\s*(?:"controller_rate"|controller_rate)\s*=\s*(?:"(\d{1,10})"|(\d{1,10}))\s*$/.exec(line);
                    if (!match) continue;
                    const value = Number(match[1] ?? match[2]);
                    if (interval(value)) resolve(value);
                }
            });
            if (typeof subscription?.unregister !== 'function') return resolve(null);
            timer = setTimeout(() => resolve(null), 1100);
            reading = true;
            Promise.resolve(api.ExecCommand('controller_rate')).catch(reject);
        });
        if (!interval(current)) return {status: 'unreadable'};
        if (!writing) return {status: 'read', value: current};
        if (current !== expected) return {status: 'changed', value: current};
        if (Date.now() > deadline) return {status: 'unreadable'};
        // A suspended client must not dispatch a stale write upon resuming.
        // Some versions return void. Bound the wait if a future client returns a promise.
        clearTimeout(timer);
        await Promise.race([
            api.ExecCommand('controller_rate ' + String(next)),
            new Promise((_, reject) => { timer = setTimeout(reject, 800); })
        ]);
        return {status: 'sent'};
    } catch {
        return {status: 'failed'};
    } finally {
        clearTimeout(timer);
        try { subscription?.unregister?.(); } catch {}
    }
}
