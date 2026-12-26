package sisr

import (
	"context"
	"testing"
	"time"

	"github.com/Alia5/SISR/cmd"
	"github.com/Alia5/SISR/config"
	"github.com/Alia5/SISR/input"
	"github.com/Alia5/SISR/sdl"
)

// No SDL handles or USB device creation are needed to exercise the poll loop.
type modeTestStore struct {
	input.DeviceStore
	pads []*input.Device
}

func (s *modeTestStore) Devices() []*input.Device { return s.pads }

func TestStudioModeWithoutInput(t *testing.T) {
	oldRequests, oldStage, oldActive := requests, OutputStage(), OutputActive()
	defer func() {
		requests = oldRequests
		outputStage.Store(oldStage)
		outputActive.Store(oldActive)
	}()
	requests = make(chan modeRequest, 1)
	store := &modeTestStore{}
	c := &cmd.SISRContext{
		DeviceStore: store,
		Config:      &cmd.SessionConfig{ControllerEmulation: &config.ControllerEmulation{}},
	}
	var session outputSession
	poll := func() {
		session.next = time.Time{}
		session.poll(context.Background(), c)
	}
	queue := func(mode string) chan int {
		t.Helper()
		if len(requests) != 0 || session.pending != nil {
			t.Fatal("previous selection still pending")
		}
		result := make(chan int, 1)
		requests <- modeRequest{mode: mode, result: result, deadline: time.Now().Add(7 * time.Second)}
		return result
	}
	for _, mode := range []string{"ns1pro", "ns2pro", "dualshock4", "xbox360", "dualsense", "dualsenseedge"} {
		result := queue(mode)
		poll()
		select {
		case code := <-result:
			if code != 0 || session.pending != nil || OutputStage() != 1 || OutputActive() || c.Config.DefaultControllerType != mode {
				t.Fatalf("empty selection incorrectly acknowledged: mode=%s code=%d stage=%d", mode, code, OutputStage())
			}
		default:
			t.Fatalf("empty selection %s waited for device discovery", mode)
		}
	}

	// A registered but unpaired pad may be waiting for Steam to move
	// its slot. The original deadline must remain in effect.
	store.pads = []*input.Device{{}}
	result := queue("dualshock4")
	poll()
	if len(result) != 0 || session.pending == nil || OutputStage() != 2 || OutputActive() {
		t.Fatal("unpaired input was treated as an empty session")
	}
	session.pending.deadline = time.Time{}
	poll()
	if session.pending != nil || len(result) != 1 || <-result != 0 {
		t.Fatal("unpaired input failed to time out normally")
	}

	result = queue("ns2pro")
	poll()
	store.pads = nil
	poll()
	if session.pending != nil || len(result) != 1 || <-result != 0 || OutputActive() {
		t.Fatal("selection stayed pending after the last pad disconnected")
	}

	// A retained physical owner must still get time to recover its mapping,
	// even if the enumeration snapshot is empty between SDL events.
	session.owner = &input.Device{RealGamepad: &sdl.Gamepad{}}
	result = queue("xbox360")
	poll()
	if len(result) != 0 || session.pending == nil || session.owner == nil {
		t.Fatal("retained owner lost its pairing grace period")
	}
}

func TestStudioSwitchOutputLatencyWithoutDevices(t *testing.T) {
	oldStage, oldActive := OutputStage(), OutputActive()
	defer func() {
		outputStage.Store(oldStage)
		outputActive.Store(oldActive)
	}()
	store, closeStore, err := input.NewDeviceStore(nil, false)
	if err != nil {
		t.Fatal(err)
	}
	defer closeStore()
	c := &cmd.SISRContext{
		DeviceStore: store,
		Config:      &cmd.SessionConfig{ControllerEmulation: &config.ControllerEmulation{}},
	}
	var session outputSession
	ctx := context.Background()
	session.poll(ctx, c)
	for _, mode := range []string{"ns1pro", "ns2pro", "dualshock4", "xbox360", "dualsense", "dualsenseedge"} {
		start := time.Now()
		result := make(chan int, 1)
		go func() { result <- SwitchOutput(mode) }()
		for len(result) == 0 && time.Since(start) < time.Second {
			session.poll(ctx, c)
			time.Sleep(time.Millisecond)
		}
		select {
		case code := <-result:
			if code != 0 || c.Config.DefaultControllerType != mode || OutputActive() {
				t.Fatalf("unexpected empty switch result for %s: %d", mode, code)
			}
			t.Logf("empty %s switch acknowledged in %s", mode, time.Since(start))
		default:
			t.Fatalf("empty %s switch exceeded one second", mode)
		}
	}
}

func TestExpiredRequestCannotChangeFreshSession(t *testing.T) {
	oldRequests, oldStage, oldActive := requests, OutputStage(), OutputActive()
	defer func() {
		requests = oldRequests
		outputStage.Store(oldStage)
		outputActive.Store(oldActive)
	}()
	requests = make(chan modeRequest, 1)
	c := &cmd.SISRContext{
		DeviceStore: &modeTestStore{},
		Config:      &cmd.SessionConfig{ControllerEmulation: &config.ControllerEmulation{DefaultControllerType: "dualshock4"}},
	}
	var session outputSession
	defer session.close()
	result := make(chan int, 1)
	requests <- modeRequest{mode: "ns2pro", result: result, deadline: time.Now().Add(-time.Second)}
	session.poll(context.Background(), c)
	if c.Config.DefaultControllerType != "dualshock4" || len(result) != 1 || <-result != -4 {
		t.Fatalf("expired selection mutated live output: %s", c.Config.DefaultControllerType)
	}
}

func TestCanceledRelayCannotSetModeInNextSession(t *testing.T) {
	oldRequests, oldStage, oldActive := requests, OutputStage(), OutputActive()
	defer func() {
		requests = oldRequests
		outputStage.Store(oldStage)
		outputActive.Store(oldActive)
	}()
	requests = make(chan modeRequest, 1)
	c := &cmd.SISRContext{
		DeviceStore: &modeTestStore{},
		Config:      &cmd.SessionConfig{ControllerEmulation: &config.ControllerEmulation{DefaultControllerType: "dualshock4"}},
	}
	var session outputSession
	defer session.close()
	previous, cancel := context.WithCancel(context.Background())
	finished := make(chan int, 1)
	go func() { finished <- SwitchOutputContext(previous, "xbox360") }()
	var req modeRequest
	select {
	case req = <-requests:
	case <-time.After(time.Second):
		cancel()
		t.Fatal("switch did not enqueue")
	}
	cancel()
	select {
	case result := <-finished:
		if result != -4 {
			t.Fatalf("unexpected canceled result: %d", result)
		}
	case <-time.After(time.Second):
		t.Fatal("old request still awaiting a new session")
	}
	requests <- req
	session.poll(context.Background(), c)
	if c.Config.DefaultControllerType != "dualshock4" || session.pending != nil {
		t.Fatal("new session accepted an old request")
	}
	if SwitchOutputContext(nil, "xbox360") != -4 || SwitchOutputContext(previous, "ns2pro") != -4 || len(requests) != 0 {
		t.Fatal("inactive relay admitted a new switch")
	}
}
