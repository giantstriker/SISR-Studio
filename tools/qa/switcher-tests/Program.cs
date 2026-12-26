// No driver, registry, Steam, or administrator privileges required.
sealed class Device : ICloakDriver, ICloakJournal
{
    public static readonly Cloak Original = new(true, true, [@"HID\A", @"HID\B"], ["one", "two"]);
    public Cloak State = Original;
    public byte[]? Record;
    public int Opens, Writes, FailAt, DropAt;
    public bool Busy, FailSave;
    public ICloakDriver Open()
    {
        if (Busy) throw new IOException("exclusive");
        Busy = true;
        Opens++;
        return this;
    }
    public void Dispose() => Busy = false;
    public bool FailReadback;
    bool failNext;
    public Cloak Read()
    {
        if (!Busy) throw new InvalidOperationException();
        if (failNext) { failNext = false; throw new IOException("interrupted readback"); }
        return State;
    }
    void Set(Cloak next)
    {
        if (!Busy) throw new InvalidOperationException();
        Writes++;
        if (Writes == FailAt) throw new IOException("write failed");
        if (Writes != DropAt) State = next;
        if (FailReadback) { failNext = true; FailReadback = false; }
    }
    public void Active(bool value) => Set(State with { Active = value });
    public void Inverse(bool value) => Set(State with { Inverse = value });
    public void Block(string[] entries) => Set(State with { Blocked = entries });
    public void Allow(string[] entries) => Set(State with { Allowed = entries });
    public CloakChange? Load() => Record == null ? null : MachineJournal.Decode(Record);
    public void Save(CloakChange value)
    {
        if (FailSave) throw new IOException("journal failure");
        Record = MachineJournal.Encode(value);
    }
    public void Clear() => Record = null;
    public HidHideSession Start() => HidHideSession.Start(Open, this, [@"HID\PAD"], ["studio"]);
    public void Recover() => HidHideSession.Recover(Open, this);
}
static class Tests
{
    static int count;
    static void Check(bool ok, string name)
    {
        if (!ok) throw new Exception(name);
        count++;
    }
    static void Fails(Action action)
    {
        try { action(); }
        catch (IOException) { count++; return; }
        throw new Exception("missing error");
    }

    static void Main()
    {
        var d = new Device();
        d.Recover();
        Check(d.Opens == 0 && d.State.Same(Device.Original), "never clear without ownership");
        foreach (bool active in new[] { false, true })
        foreach (bool inverse in new[] { false, true })
        {
            d = new Device { State = Device.Original with { Active = active, Inverse = inverse } };
            var before = d.State;
            using (d.Start())
            {
                Check(d.State.Same(new(true, false, [@"HID\PAD"], ["studio"])), "lease");
                Check(d.Load()!.Before.Same(before), "durable snapshot");
            }
            Check(d.State.Same(before) && d.Record == null, "round trip");
        }
        d = new Device { FailSave = true };
        Fails(() => d.Start());
        Check(d.Writes == 0 && d.Record == null, "must persist first");
        for (int i = 1; i <= 5; i++)
        {
            d = new Device { FailAt = i };
            Fails(() => d.Start());
            Check(d.State.Same(Device.Original) && d.Record == null && d.Opens == 1, $"apply rollback {i}");
            d = new Device();
            var session = d.Start();
            d.FailAt = d.Writes + i;
            Fails(session.Restore);
            Check(d.Record != null, "failed restore must keep journal");
            session.Restore();
            session.Restore();
            Check(d.State.Same(Device.Original) && d.Record == null, $"restore retry {i}");
        }
        d = new Device { DropAt = 3 };
        Fails(() => d.Start());
        Check(d.State.Same(Device.Original), "ignored write detected by readback");
        d = new Device();
        _ = d.Start(); // emulate helper death
        d.State = d.State with { Blocked = [@"HID\PAD", @"HID\FOREIGN"], Allowed = ["other", "studio"] };
        d.Recover();
        d.Recover();
        Check(d.State.Same(new(true, true, [@"HID\A", @"HID\B", @"HID\FOREIGN"], ["one", "two", "other"])),
              "foreign edits survive restart");
        d = new Device();
        using (var lease = d.Start())
        {
            d.FailAt = d.Writes + 1;
            Fails(() => lease.AddCloakedHids([@"HID\NEW"]));
            Check(lease.AddCloakedHids([@"hid\new", @"HID\NEW", ""]) == 1, "retry failed write");
            Check(lease.AddCloakedHids([@"HID\NEW"]) == 0, "idempotent");
            d.DropAt = d.Writes + 1;
            Fails(() => lease.AddCloakedHids([@"HID\RETRY"]));
            Check(lease.AddCloakedHids([@"HID\RETRY"]) == 1, "retry dropped write");
            d.State = d.State with { Blocked = [..d.State.Blocked, @"HID\THIRD"] };
            lease.AddCloakedHids([@"HID\THIRD"]);
            d.FailReadback = true;
            Fails(() => lease.AddCloakedHids([@"HID\AMBIGUOUS"]));
            Check(lease.AddCloakedHids([@"HID\DIFFERENT"]) == 1, "distinct next batch");
        }
        Check(d.State.Same(Device.Original with { Blocked = [@"HID\A", @"HID\B", @"HID\THIRD"] }),
              "unconfirmed write reverted and preexisting hotplug kept");
        d = new Device();
        using (var lease = d.Start())
        {
            d.Busy = true;
            Fails(() => lease.AddCloakedHids([@"HID\NEW"]));
            d.Busy = false;
            int total = 0;
            Parallel.For(0, 100, i => Interlocked.Add(ref total, lease.AddCloakedHids([@"HID\NEW"])));
            Check(total == 1, "exclusive port failure retry, concurrent duplicate");
        }
        Check(d.State.Same(Device.Original), "no leaked hotplug devices");
        Console.WriteLine($"Switcher recovery passed {count} checks");
    }
}
