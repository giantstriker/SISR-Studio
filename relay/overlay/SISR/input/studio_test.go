//go:build studio

package input

import (
	"context"
	"github.com/Alia5/SISR/sdl"
	"testing"
	"time"
)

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
	for _, bad := range []modelID{{}, {0x54c, 0}, {0, 0x5c4}, {0x45e, 0x28e}} {
		if b.ready(now, true, bad, 27) {
			t.Fatal("model mismatch authorized")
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
	for _, serial := range []string{"020bf619a500", "1111020BF619A500", "VIIPERNS2PRO", "VIIPER-NS2PRO-00", "viiper-ns2pro-01", "296013F",
		"A5:FA:9C:CF:92:00", "00-92-cf-9c-fa-a5", "a5fe9ccf9200", "0092CF9CFEA5",
		"DSa5fa9ccf9200", "DSEa5fe9ccf9200",
		"E55700GTD1190A500", "E55701GTD1190A500", "E55E00GTD1190A500", "E55E01GTD1190A500"} {
		if !studioOutput("Controller", serial) {
			t.Fatal("Studio serial not recognized")
		}
	}
	if !studioOutput("Studio Virtual Xbox", "") || !studioOutput("VIIPER Controller", "") ||
		studioOutput("PS4 Controller", "real") {
		t.Fatal("controller name check failed")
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
