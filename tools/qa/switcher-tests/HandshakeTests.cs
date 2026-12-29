static class HandshakeTests
{
    static void CheckModelChanges(Action<bool,string> check, Action<Action> fails)
    {
        int pid = Environment.ProcessId;
        bool stopped = false;
        bool stop() => stopped;
        int scans = 0, changes = 0;
        var tree = new Dictionary<string,Node>();
        Dictionary<string,Node> scan() { scans++; return tree; }
        void apply(string id) { changes++; }
        ShieldHandshake.ConfirmRelay(pid, stop, scan, apply);
        check(scans == 0, "ordinary rescans do not inventory devices for a relay change");
        using var request = new EventWaitHandle(false, EventResetMode.ManualReset, @"Local\SISR.GIH.RelayPending." + pid);
        foreach (var model in new[] { "054C&PID_09CC","054C&PID_0CE6","054C&PID_0DF2","045E&PID_028E","057E&PID_2009","057E&PID_2069" })
        {
            string hardware = "VID_" + model;
            string tag = (model == "054C&PID_09CC" ? "1111" : "") + "C1EA054CD4A1";
            var root = new Node(@"ROOT\USB\0000", "USB", "", @"ROOT\USBIP_WIN2\UDE", "", Guid.Empty, "");
            var serial = root with { Id = $@"USB\{hardware}\{tag}", Hardware = "", Parent = root.Id };
            var inner = serial with { Id = $@"USB\{hardware}&MI_00\PORT", Parent = serial.Id };
            var pad = inner with { Id = $@"HID\{hardware}&MI_00\1&X&0", Class="HIDCLASS", Hardware="HID_DEVICE_SYSTEM_GAME", Parent=inner.Id };
            tree = new[] {root, serial, inner, pad}.ToDictionary(n => n.Id);
            changes = 0;
            ShieldHandshake.ConfirmRelay(pid,stop,scan,apply);
            check(changes == 0,"no request for this instance");
            using var reply = new EventWaitHandle(false,EventResetMode.ManualReset,
                @"Local\SISR.GIH.Relay-" + pad.Id.Replace('\\','#') + "." + pid);
            tree[root.Id] = root with {Hardware="USB_HUB"};
            ShieldHandshake.ConfirmRelay(pid,stop,scan,apply);
            tree[root.Id] = root;
            tree[serial.Id] = serial with { Id = serial.Id + "0" };
            ShieldHandshake.ConfirmRelay(pid,stop,scan,apply);
            tree[serial.Id] = serial;
            tree[pad.Id] = pad with { Service = "MOUHID" };
            ShieldHandshake.ConfirmRelay(pid,stop,scan,apply);
            tree[pad.Id] = pad;
            tree[pad.Id+"2"] = pad with { Id=pad.Id+"2" };
            ShieldHandshake.ConfirmRelay(pid,stop,scan,apply);
            tree.Remove(pad.Id+"2");
            check(changes == 0 && !reply.WaitOne(0), "reject physical, different serial, mouse or ambiguous " + model);
            fails(() => ShieldHandshake.ConfirmRelay(pid,stop,scan,_=>throw new IOException("simulated cloak failure")));
            ShieldHandshake.ConfirmRelay(pid,stop,scan,_=>stopped=true);
            check(!reply.WaitOne(0), "no Ready after failed verification or concurrent stop");
            stopped = false;
            ShieldHandshake.ConfirmRelay(pid,stop,scan,apply);
            check(changes == 1 && reply.WaitOne(100),"exact relay was confirmed " + model);
        }
    }

    public static void Run(Action<bool,string> check, Action<Action> fails)
    {
        CheckModelChanges(check, fails);
        // Use a private mutex. The installer must not signal a running session.
        using (var gate = new Mutex(true))
        {
            int restores = 0;
            int busy = Task.Run(() => Program.RestoreIfIdle(gate, () => ++restores)).GetAwaiter().GetResult();
            check(busy == 4 && restores == 0, "an upgrade respects an active lease");
            gate.ReleaseMutex();
            check(Program.RestoreIfIdle(gate, () => ++restores) == 1 && restores == 1, "return the recovery status");
            fails(() => Program.RestoreIfIdle(gate, () => throw new IOException("simulated recovery error")));
            check(Task.Run(() => Program.RestoreIfIdle(gate, () => 0)).GetAwaiter().GetResult() == 0,
                "always release the upgrade gate after an exception");
        }
        int pid = Environment.ProcessId;
        Program.ValidateShieldRequest(true, [], ["studio"]);
        Program.ValidateShieldRequest(false, [@"HID\RELAY"], ["studio"]);
        fails(() => Program.ValidateShieldRequest(true, [], []));
        fails(() => Program.ValidateShieldRequest(true, [], [" "]));
        fails(() => Program.ValidateShieldRequest(false, [], ["studio"]));
        fails(() => Program.ValidateShieldRequest(false, [@"USB\DEVICE"], ["studio"]));
        fails(() => Program.ValidateShieldRequest(false, [@"HID\"], ["studio"]));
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
            Program.ConfirmShield(null, () => false, () => throw new Exception("legacy rescan"));
            fails(() => Program.ConfirmShield(applied, () => false, () =>
            {
                Ds4.CollectPhysicalGamepadHids(() => throw new IOException("incomplete inventory"));
                return null;
            }));
            check(!reply.WaitOne(0), "inventory failure cannot authorize standby");
            bool stopped = false;
            try
            {
                Program.ConfirmShield(applied, () => stopped, () => { stopped = true; return null; });
                throw new Exception("ignored stop during rescan");
            }
            catch (OperationCanceledException) { check(!reply.WaitOne(0), "stop wins over Ready"); }
            if (early)
            {
                Program.ConfirmShield(applied, () => false, () =>
                {
                    check(Ds4.CollectPhysicalGamepadHids(() => new()).Count == 0, "complete empty scan");
                    return null;
                });
            }
            else
            {
                var driver = new Device();
                using var session = driver.Start();
                var rules = driver.State;
                int opens = driver.Opens, writes = driver.Writes;
                for (int i = 0; i < 100; i++) session.AddCloakedHids([@"hid\pad"]);
                check(driver.Opens == opens, "idle repeats never reopen the device");
                foreach (var changed in new[] {
                    rules with { Active = false }, rules with { Inverse = true },
                    rules with { Blocked = [@"HID\FOREIGN"] }, rules with { Allowed = ["other"] }
                })
                {
                    driver.State = changed;
                    fails(() => Program.ConfirmShield(applied, () => false, () => session));
                    check(!reply.WaitOne(0) && driver.State.Same(changed) && driver.Writes == writes,
                        "changed lease cannot be acknowledged or overwritten");
                }
                driver.State = rules with { Blocked = [@"HID\FOREIGN", @"hid\pad"], Allowed = ["other", "STUDIO"] };
                Program.ConfirmShield(applied, () => false, () =>
                {
                    check(session.AddCloakedHids([@"HID\ARRIVAL"]) == 1, "arrival concurrent with Ready");
                    return session;
                });
                check(driver.State.Blocked.Contains(@"HID\FOREIGN") && driver.State.Allowed.Contains("other"),
                      "additional settings preserved");
                session.Restore();
                fails(session.VerifyApplied);
            }
            check(reply.WaitOne(200), "receipt after successful setup");
        }
        CheckInventory(check);
    }

    static void CheckInventory(Action<bool, string> check)
    {
        const string host = @"PCI\CHIPSET";
        const string usb = @"USB\VID_054C&PID_0DF2\DS";
        const string bt = @"BTHENUM\PAD";
        const string virtualBus = @"ROOT\USBIP_WIN2";
        const string composite = @"USB\VID_1234&PID_2345\KBM";
        const string game = "HID_DEVICE_UP:0001_U:0005";
        var nodes = new Dictionary<string, Node>();
        void Add(string id, string parent, string usage = "") =>
            nodes[id] = new Node(id, "", "", usage, "", Guid.Empty, parent);
        Add(host, "");
        Add(usb, host);
        Add(bt, host);
        Add(virtualBus, host);
        Add(composite, host);
        Add(@"HID\DS", usb, game);
        Add(@"HID\DS_ALT", usb);
        Add(@"HID\BT", bt, game);
        Add(@"HID\VIIPER", usb, game);
        Add(@"HID\RELAY", virtualBus, game);
        Add(@"HID\COMPOSITE", composite, game);
        Add(@"HID\KEYS", composite, "HID_DEVICE_UP:0001_U:0006");
        Add(@"HID\DISCONNECTED", "missing", game);
        var hids = Ds4.CollectPhysicalGamepadHids(() => nodes);
        check(hids.ToHashSet().SetEquals([@"HID\DS", @"HID\DS_ALT", @"HID\BT"]),
              "include physical USB and Bluetooth only, protect keyboards and exclude virtual relays");

        var scanned = new HashSet<string>();
        var errors = new List<string>();
        var candidates = Ds4.DetectAllOwnedOrStale(nodes, id =>
        {
            scanned.Add(id);
            if (id == usb) throw new IOException("marker unavailable");
            return false;
        }, errors.Add);
        check(scanned.SetEquals([usb, composite]) && candidates.Count == 0 && errors.Count == 1 &&
              errors[0].Contains(usb), "one unreadable marker must not skip later USB checks");
    }
}
