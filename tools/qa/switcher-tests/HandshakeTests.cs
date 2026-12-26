static class HandshakeTests
{
    public static void Run(Action<bool,string> check, Action<Action> fails)
    {
        int pid = Environment.ProcessId;
        // These are private to this QA process. No elevated helper is launched.
        fails(() => ShieldHandshake.OpenReady(pid).Dispose());
        fails(() => ShieldHandshake.OpenApplied(pid).Dispose());
        foreach (bool early in new[] { true, false })
        {
            using var host = new EventWaitHandle(false, EventResetMode.ManualReset,
                @"Local\SISR.GIH.Ready." + pid, out bool fresh);
            using var reply = new EventWaitHandle(false, EventResetMode.ManualReset,
                @"Local\SISR.GIH.Applied." + pid, out bool replyFresh);
            check(fresh && replyFresh, "no event survives a lease");
            if (early) host.Set();
            using var ready = ShieldHandshake.OpenReady(pid);
            using var applied = ShieldHandshake.OpenApplied(pid);
            check(ready.WaitOne(0) == early, "preserve first frame on both sides of OpenEvent");
            if (!early) host.Set();
            check(ready.WaitOne(200) && !reply.WaitOne(0), "Ready does not imply Applied");
            ShieldHandshake.Confirm(null);
            check(!reply.WaitOne(0), "legacy handshakes need no reply");
            ShieldHandshake.Confirm(applied);
            check(reply.WaitOne(200), "receipt after successful setup");
        }
    }
}
