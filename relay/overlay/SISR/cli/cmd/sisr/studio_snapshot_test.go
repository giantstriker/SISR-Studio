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
	var s SISR
	s.NoSteam = true
	if err := s.Run(config.Global{}); err == nil || err.Error() != "Studio requires Steam and verified gamepad input" {
		t.Fatal("input mode guard failed", err)
	}
	for _, mode := range []string{"keyboard", "mouse", "test", "dualsensepro"} {
		if SwitchOutput(mode) != -1 {
			t.Fatal("unexpected output mode accepted", mode)
		}
	}
}

func TestRepeatedOutputSessionsCycleJoystickDiscoveryCleanly(t *testing.T) {
	var state relaySDL
	calls, quits, bumps := 0, 0, 0
	quit := func() { quits++ }
	bump := func(time.Time) { bumps++ }
	init := func() error {
		calls++
		if calls == 1 {
			return context.Canceled
		}
		return nil
	}
	if err := state.ensureJoystick(quit, bump, init); err == nil || state.joystick || quits != 0 || bumps != 0 {
		t.Fatal("unsuccessful initialization retained")
	}
	for range 8 {
		if err := state.ensureJoystick(quit, bump, init); err != nil {
			t.Fatal(err)
		}
	}
	if calls != 9 || quits != 7 || bumps != 7 {
		t.Fatalf("expected clean per-session joystick cycle, got calls=%d quits=%d bumps=%d", calls, quits, bumps)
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
	refreshStudioState(c, nil)
	var result struct {
		Version  string
		Devices  []any
		USBModel *string
	}
	if err := json.Unmarshal(<-out, &result); err != nil || result.Devices == nil || len(result.Devices) != 0 || result.USBModel == nil || *result.USBModel != "" {
		t.Fatalf("bad snapshot: %v %v", result, err)
	}
	studioState.Store(nil)
	if data := StudioSnapshot(); data != nil {
		t.Fatal("stale state after shutdown")
	}
}
