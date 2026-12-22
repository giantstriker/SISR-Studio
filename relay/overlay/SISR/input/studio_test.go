//go:build studio

package input

import (
	"github.com/Alia5/SISR/sdl"
	"testing"
)

func TestStudioDisconnectCleanup(t *testing.T) {
	store, done, err := NewDeviceStore(false, false)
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
