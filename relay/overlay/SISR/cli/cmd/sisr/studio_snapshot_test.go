package sisr

import (
	"context"
	"encoding/json"
	"github.com/Alia5/SISR/cmd"
	"github.com/Alia5/SISR/config"
	"github.com/Alia5/SISR/input"
	"testing"
	"time"
)

func TestStudioRefusesAlternateInputModes(t *testing.T) {
	previous := BaseContext
	defer func() { BaseContext = previous }()
	BaseContext = input.WithSourceCheck(context.Background(), func(string) bool { return true })
	for _, noSteam := range []bool{true, false} {
		var s SISR
		s.NoSteam = noSteam
		s.KeyboardMouseEmulation = !noSteam
		if err := s.Run(config.Global{}); err == nil || err.Error() != "Studio requires Steam and verified gamepad input" {
			t.Fatal("input mode guard failed", err)
		}
	}
	for _, mode := range []string{"keyboard", "mouse", "test", "dualsensepro"} {
		if SwitchOutput(mode) != -1 {
			t.Fatal("unexpected output mode accepted", mode)
		}
	}
}

func TestRepeatedOutputSessionsPreserveJoystickDiscovery(t *testing.T) {
	var state relaySDL
	calls := 0
	init := func() error {
		calls++
		if calls == 1 {
			return context.Canceled
		}
		return nil
	}
	if err := state.ensureJoystick(init); err == nil || state.joystick {
		t.Fatal("unsuccessful initialization retained")
	}
	for range 8 {
		if err := state.ensureJoystick(init); err != nil {
			t.Fatal(err)
		}
	}
	if calls != 2 {
		t.Fatalf("expected one retry and one retained reference, got %d calls", calls)
	}
	var previous *relaySDL
	for range 3 {
		if err := onRelayThread(func(now *relaySDL) error {
			if previous != nil && previous != now {
				return context.Canceled
			}
			previous = now
			return nil
		}); err != nil {
			t.Fatal("output sessions used different SDL owners")
		}
	}
}

func TestStudioSnapshot(t *testing.T) {
	studioState.Store(nil)
	requested.Store(false)
	defer func() { studioState.Store(nil); requested.Store(false) }()
	store, closeStore, err := input.NewDeviceStore(nil, false)
	if err != nil {
		t.Fatal(err)
	}
	defer closeStore()
	c := &cmd.SISRContext{DeviceStore: store}
	out := make(chan []byte, 1)
	go func() { out <- StudioSnapshot() }()
	limit := time.Now().Add(time.Second)
	for !requested.Load() && time.Now().Before(limit) {
		time.Sleep(time.Millisecond)
	}
	refreshStudioState(c)
	var result struct {
		Version string
		Devices []any
	}
	if err := json.Unmarshal(<-out, &result); err != nil || result.Devices == nil || len(result.Devices) != 0 {
		t.Fatalf("bad snapshot: %v %v", result, err)
	}
	studioState.Store(nil)
	if data := StudioSnapshot(); data != nil {
		t.Fatal("stale state after shutdown")
	}
}
