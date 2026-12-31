//go:build studio

package input

import (
	"context"
	"github.com/Alia5/SISR/sdl"
	"testing"
	"time"
)

func TestGordonRequiresSelectedSteamSlot(t *testing.T) {
	now := time.Now()
	live := true
	for _, pid := range []uint16{0x1102, 0x1142} {
		sc := modelID{0x28de, pid}
		b := sourceBinding{model: sc, check: func(path string) bool { return live && path == "Studio/Gordon" }}
		if b.physical(now) {
			t.Fatal("raw device accepted")
		}
		b.handle = 99
		if !b.ready(now, true, sc, 99) {
			t.Fatal("mapped slot rejected")
		}
		if b.ready(now, true, sc, 100) || b.ready(now, true, modelID{0x45e, 0x28e}, 99) || b.ready(now, true, modelID{0x28de, 0x11ff}, 99) {
			t.Fatal("wrong slot accepted")
		}
		live = false
		if b.ready(now, true, sc, 99) {
			t.Fatal("selection change ignored")
		}
		live = true
	}
}

func TestSourceRequiresPhysicalInterfaceAndSteam(t *testing.T) {
	now := time.Now()
	model := modelID{0x54c, 0x5c4}
	live := true
	ctx := WithSourceCheck(context.Background(), func(path string) bool { return live && path == "physical" })
	b := sourceBinding{path: "physical", model: model, handle: 27}
	if SourceCheck(context.Background()) != nil || b.ready(now, true, model, 27) {
		t.Fatal("unconfigured store enabled output")
	}
	b.check = SourceCheck(ctx)
	if !b.ready(now, true, model, 27) {
		t.Fatal("valid physical + Steam pair was denied")
	}
	for _, bad := range []modelID{{}, {0x54c, 0}, {0, 0x5c4}, {0x1234, 0x5678}} {
		if b.ready(now, true, bad, 27) {
			t.Fatal("model mismatch authorized")
		}
	}
	for _, sv := range []modelID{{0x045e, 0x028e}, {0x28de, 0x11ff}} {
		if !b.ready(now, true, sv, 27) {
			t.Fatal("steam virtual model was denied")
		}
	}
	if b.ready(now, false, model, 27) || b.ready(now, true, model, 0) || b.ready(now, true, model, 28) {
		t.Fatal("disconnect or stale Steam slot authorized")
	}
	live = false
	if b.ready(now.Add(time.Second), true, model, 27) {
		t.Fatal("expired HID proof authorized")
	}
	live = true
	for _, bad := range []string{"", "keyboard", "virtual", "anonymous XInput"} {
		b := sourceBinding{path: bad, model: model, handle: 27, check: SourceCheck(ctx)}
		if b.ready(now, true, model, 27) {
			t.Fatalf("unverified path %q authorized", bad)
		}
	}
	b.handle = 0
	if b.ready(now.Add(2*time.Second), true, model, 27) {
		t.Fatal("unpaired physical source authorized")
	}
}

func TestSourceRevocationRejectsPendingAttach(t *testing.T) {
	// Opaque identities only. Do not call SDL in the asynchronous attach path.
	r, m := new(sdl.Gamepad), new(sdl.Gamepad)
	d := Device{RealGamepad: r, SteamVirtualGamepad: m, source: sourceBinding{active: true}}
	token := d.SourceGeneration()
	if !d.AcceptsAttach(r, m, token) || d.AcceptsAttach(m, r, token) {
		t.Fatal("wrong pair identity")
	}
	d.RealGamepad = nil
	if d.CheckOutputSource() || d.AcceptsAttach(r, m, token) {
		t.Fatal("disconnected controller authorized")
	}
	d.RealGamepad, d.source.active = r, true
	if d.AcceptsAttach(r, m, token) || !d.AcceptsAttach(r, m, d.SourceGeneration()) {
		t.Fatal("stale attach after reconnect")
	}
	d.SteamVirtualGamepad = nil
	if d.CheckOutputSource() {
		t.Fatal("physical controller without Steam authorized")
	}
}

func TestNoStudioLoopback(t *testing.T) {
	for _, serial := range []string{"020bf619a500", "020bf619a501", "02-0b-f6-19-a5-0f",
		"1111020BF619A500", "1111020BF619A501", "1111020BF619A50F",
		"VIIPERNS2PRO", "VIIPER-NS2PRO-00", "viiper-ns2pro-01", "viiper-ns1pro-02", "296013F",
		"A5:FA:9C:CF:92:00", "A5:FA:9C:CF:92:01", "00-92-cf-9c-fa-a5", "0f-92-cf-9c-fa-a5",
		"a5fe9ccf9200", "a5fe9ccf9202", "0092CF9CFEA5", "0192CF9CFEA5",
		"DSa5fa9ccf9200", "DSa5fa9ccf920f", "DSEa5fe9ccf9200", "DSEa5fe9ccf9203",
		"E55700GTD1190A500", "E55701GTD1190A500", "E55701GTD1190A502",
		"E55E00GTD1190A500", "E55E01GTD1190A500", "E55E01GTD1190A50F"} {
		if !studioOutput("Controller", serial) {
			t.Fatalf("Studio serial %q not recognized", serial)
		}
	}
	if studioOutput("PS4 Controller", "1111020BF619A510") ||
		studioOutput("DualSense", "A5:FA:9C:CF:92:10") ||
		studioOutput("DualSense", "10-92-cf-9c-fa-a5") {
		t.Fatal("out-of-range suffix falsely matched")
	}
	if !studioOutput("Studio Virtual Xbox", "") || !studioOutput("VIIPER Controller", "") ||
		studioOutput("PS4 Controller", "real") ||
		studioOutput("VIIPER DualShock 4", "gihsrcds4001") ||
		studioOutput("PS4 Controller", "0000gihsrcds4001") ||
		studioOutput("PS4 Controller", "1111C1EA054CD4A1") ||
		studioOutput("PS4 Controller", "c1:ea:05:4c:d4:a1") ||
		studioOutput("PS4 Controller", "a1-d4-4c-05-ea-c1") {
		t.Fatal("controller name check failed")
	}
}

func TestGihSourceRecognizedAsPhysical(t *testing.T) {
	now := time.Now()
	ctx := WithSourceCheck(context.Background(), func(string) bool { return false })
	for _, serial := range []string{"0000gihsrcds4001", "1111C1EA054CD4A1", "c1:ea:05:4c:d4:a1", "a1d44c05eac1"} {
		b := sourceBinding{
			path:      `\\?\hid#vid_054c&pid_09cc#usbip`,
			model:     modelID{0x054c, 0x09cc},
			handle:    42,
			check:     SourceCheck(ctx),
			gihSource: isGihSourceSerial(serial),
		}
		if !b.ready(now, true, modelID{0x045e, 0x028e}, 42) {
			t.Fatalf("source %q was not authorized with Steam virtual model", serial)
		}
	}
}

func TestStudioDisconnectCleanup(t *testing.T) {
	store, done, err := NewDeviceStore(nil, false)
	if err != nil {
		t.Fatal(err)
	}
	defer done()
	ds := store.(*deviceStore)
	for i := 0; i < 100; i++ {
		ds.devices[7] = &Device{}
		ds.deviceIdxOrder = []sdl.GamepadID{3, 7, 9}
		if err := ds.CloseGamePad(7); err != nil {
			t.Fatal(err)
		}
		if len(ds.deviceIdxOrder) != 2 || ds.deviceIdxOrder[0] != 3 || ds.deviceIdxOrder[1] != 9 || !ds.Empty() {
			t.Fatal("stale device retained")
		}
		if err := ds.CloseGamePad(7); err != nil {
			t.Fatal(err)
		}
	}
}

func TestEmbeddedShutdownCleanup(t *testing.T) {
	done := make(chan struct{})
	bridge := &viiperBridge{shutdown: done}
	bridge.embeddedServer.Store(true)
	if bridge.embeddedShutdown() {
		t.Fatal("live output must remove its device on mode change")
	}
	close(done)
	if !bridge.embeddedShutdown() {
		t.Fatal("embedded bus shutdown owns remaining device cleanup")
	}
	bridge.embeddedServer.Store(false)
	if bridge.embeddedShutdown() {
		t.Fatal("external server must still receive removal")
	}
}

func TestXboxRelayRevisionRequiresALiveHost(t *testing.T) {
	x := modelID{0x045e, 0x028e}
	if !privateXbox(x, 0x3531) || privateXbox(x, 0x114) || privateXbox(modelID{0x28de, 0x11ff}, 0x3531) {
		t.Fatal("Xbox identity")
	}
	var live bool
	b := sourceBinding{path: "XInput#3", model: x, xboxRelay: true, handle: 26, check: func(s string) bool { return live && s == "Studio/XboxRelay" }}
	now := time.Now()
	if b.ready(now, true, x, 26) {
		t.Fatal("unverified topology")
	}
	live = true
	if !b.ready(now.Add(time.Second), true, x, 26) {
		t.Fatal("verified Xbox refused")
	}
	live = false
	if b.ready(now.Add(2*time.Second), true, x, 26) {
		t.Fatal("stale Xbox accepted")
	}
}
