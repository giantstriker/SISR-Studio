//go:build studio

package sisr

import (
	"context"
	"encoding/json"
	"io"
	"net"
	"testing"
	"time"

	"github.com/Alia5/SISR/cmd"
	"github.com/Alia5/SISR/input"
	"github.com/Alia5/SISR/input/viiperdevice"
	"github.com/Alia5/SISR/sdl"
	"github.com/Alia5/VIIPER/viiperclient"
)

type simulatedBridge struct {
	input.ViiperBridge
	viiperclient.LocalEndpoint
	host  net.Conn
	count int
}

func (b *simulatedBridge) Ready() bool                                { return true }
func (b *simulatedBridge) IsCreateDeviceScheduled(sdl.GamepadID) bool { return false }
func (b *simulatedBridge) Open(context.Context, uint32, string) (net.Conn, error) {
	c, h := net.Pipe()
	b.host = h
	go func() { defer h.Close(); _, _ = io.Copy(io.Discard, h) }()
	return c, nil
}
func (b *simulatedBridge) CreateDevice(ctx context.Context, _ sdl.GamepadID, mode string) (chan *viiperdevice.Device, chan error) {
	pads := make(chan *viiperdevice.Device, 1)
	errs := make(chan error, 1)
	s, err := viiperclient.NewLocal(b).OpenStream(ctx, 1, "1")
	if err != nil {
		errs <- err
	} else {
		b.count++
		pads <- viiperdevice.New(s, &viiperclient.Device{Type: mode}, nil)
	}
	return pads, errs
}

func TestUSBDisconnectReconnectsSelectedModeWhileUnpaired(t *testing.T) {
	var o outputSession
	defer o.close()
	b := &simulatedBridge{}
	now := time.Now()
	poll := func(mode string) {
		o.maintain(context.Background(), b, mode, now)
		o.maintain(context.Background(), b, mode, now)
	}
	mode := "dualsenseedge"
	poll(mode)
	if b.count != 0 {
		t.Fatal("USB created before first pair")
	}
	o.armed = true
	poll(mode)
	if b.count != 1 || o.output == nil || o.output.Pad.Info().Type != mode {
		t.Fatal("initial connection failed")
	}
	pad := o.output.Pad
	defer studioState.Store(nil)
	requested.Store(true)
	refreshStudioState(&cmd.SISRContext{DeviceStore: &modeTestStore{}}, &o)
	var snapshot struct {
		USBModel string
		Devices  []any
	}
	if err := json.Unmarshal(studioState.Load().data, &snapshot); err != nil || snapshot.USBModel != mode || len(snapshot.Devices) != 0 {
		t.Fatalf("neutral USB must be visible independently: %v %v", snapshot, err)
	}
	now = now.Add(time.Second)
	poll(mode)
	if o.output.Pad != pad || b.count != 1 {
		t.Fatal("lost mapping recreated USB")
	}
	_ = b.host.Close()
	select {
	case <-pad.DeviceCtx.Done():
	case <-time.After(2 * time.Second):
		t.Fatal("closed host not detected")
	}
	if o.usbModel() != "" {
		t.Fatal("USB disconnected but still reported online")
	}
	poll(mode)
	if o.output != nil || b.count != 1 {
		t.Fatal("missing retry delay")
	}
	now = now.Add(time.Second)
	poll(mode)
	if o.output == nil || o.output.Pad == pad || o.output.Pad.Info().Type != mode || b.count != 2 {
		t.Fatal("same-model reconnect failed")
	}
	pad = o.output.Pad
	mode = "ns2pro"
	poll(mode)
	if !pad.IsClosed() || o.output != nil {
		t.Fatal("old model retained")
	}
	now = now.Add(time.Second)
	poll(mode)
	if o.output == nil || o.output.Pad.Info().Type != mode || b.count != 3 {
		t.Fatal("new model not retained during source loss")
	}
}

func TestPhysicalReplugReleasesOnceAndRestoresSameUSB(t *testing.T) {
	for _, early := range []bool{false, true} {
		t.Run(map[bool]string{false: "timeout", true: "steam-recovered"}[early], func(t *testing.T) {
			ctx := context.Background()
			mode := "dualshock4"
			b := &simulatedBridge{}
			initial := &input.Device{RealGamepad: new(sdl.Gamepad)}
			o := outputSession{armed: true, owner: initial}
			defer o.close()
			start := time.Now()
			step := func(ms int, mapped, empty bool, d *input.Device) {
				t.Helper()
				now := start.Add(time.Duration(ms) * time.Millisecond)
				if !o.recoverSlot(mode, now, mapped, empty, d) {
					o.maintain(ctx, b, mode, now)
					o.maintain(ctx, b, mode, now)
				}
			}
			step(0, true, false, nil)
			first := o.output.Pad
			// A game launch can drop Steam for seconds, but cannot close USB.
			step(100, false, false, initial)
			step(3000, false, false, initial)
			step(3100, false, true, nil) // empty snapshot with a live original pad
			step(3200, false, false, initial)
			step(5500, false, false, initial)
			if first.IsClosed() {
				t.Fatal("game launch reset USB")
			}
			initial.RealGamepad = nil
			o.owner = nil
			step(6000, false, true, nil)
			step(10000, false, false, nil) // unverified HID cannot arm the timer
			step(13000, false, false, nil)
			fresh := &input.Device{RealGamepad: new(sdl.Gamepad)}
			step(14000, false, false, fresh)
			step(15000, false, false, nil) // interrupted physical verification
			step(15500, false, false, fresh)
			step(17499, false, false, fresh)
			if first.IsClosed() || b.count != 1 {
				t.Fatal("premature reset")
			}
			step(17500, false, false, fresh)
			if !first.IsClosed() || o.output != nil || b.count != 1 {
				t.Fatal("did not free the conflicting slot")
			}
			if early {
				o.owner = fresh
				step(17800, true, false, nil)
			} else {
				step(18999, false, false, fresh)
				if o.output != nil || b.count != 1 {
					t.Fatal("did not wait for Steam")
				}
				step(19000, false, false, fresh)
			}
			if b.count != 2 || o.usbModel() != mode {
				t.Fatal("original model not restored")
			}
			step(23000, false, false, fresh)
			step(27000, false, false, fresh)
			if b.count != 2 || o.usbModel() != mode {
				t.Fatal("slot repeatedly released")
			}
		})
	}
}

func TestLayoutRecoveryLimitsForcedRequests(t *testing.T) {
	now := time.Now()
	var f layoutRecovery
	due := func(ms int, missing bool) bool { return f.due(now.Add(time.Duration(ms)*time.Millisecond), missing) }
	if due(0, false) || !due(2000, false) || due(3000, true) || due(3800, true) || !due(4000, true) || due(8999, true) || !due(9000, true) || due(18999, true) || !due(19000, true) {
		t.Fatal("recovery backoff violated")
	}
	if due(50000, false) || due(51000, true) || due(51500, false) || due(55000, true) || !due(55800, true) {
		t.Fatal("reasserted on short drop or unplug")
	}
}

func TestEnsureJoystickCyclesCleanlyAcrossRepeatedSessions(t *testing.T) {
	var s relaySDL
	var events []string
	quit := func() { events = append(events, "quit") }
	bump := func(time.Time) { events = append(events, "bump") }
	init := func() error { events = append(events, "init"); return nil }
	if err := s.ensureJoystick(quit, bump, init); err != nil || !s.joystick {
		t.Fatalf("first session init failed: %v", err)
	}
	if err := s.ensureJoystick(quit, bump, init); err != nil || !s.joystick {
		t.Fatalf("second session cycle failed: %v", err)
	}
	want := []string{"init", "quit", "bump", "init"}
	if len(events) != len(want) {
		t.Fatalf("unexpected sequence %v, want %v", events, want)
	}
	for i := range want {
		if events[i] != want[i] {
			t.Fatalf("step %d = %q, want %q", i, events[i], want[i])
		}
	}
}

func TestGlobalHotSwitchWaitsForRemovalAndUsesLatestModel(t *testing.T) {
	o := outputSession{armed: true}
	defer o.close()
	b := &simulatedBridge{}
	start := time.Now()
	poll := func(mode string, offset time.Duration) {
		for i := 0; i < 2; i++ {
			o.maintain(context.Background(), b, mode, start.Add(offset))
		}
	}
	poll("dualshock4", 0)
	if o.usbModel() != "dualshock4" {
		t.Fatal("missing first device")
	}
	old := o.output.Pad
	poll("xbox360", time.Second)
	if !old.IsClosed() || o.usbModel() != "" {
		t.Fatal("old device retained")
	}
	poll("ns2pro", time.Second+modelDisconnectInterval-time.Millisecond)
	if b.count != 1 || o.output != nil {
		t.Fatal("overlapping models")
	}
	poll("dualsense", time.Second+modelDisconnectInterval)
	if b.count != 2 || o.usbModel() != "dualsense" {
		t.Fatal("stale mode won")
	}
	poll("dualsense", 3*time.Second)
	if b.count != 2 {
		t.Fatal("same model re-created")
	}
}

func TestSupersededModelCancelsInflightCreate(t *testing.T) {
	var o outputSession
	defer o.close()
	b := &simulatedBridge{}
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	o.armed, o.cancel, o.creating = true, cancel, "dualsense"
	o.failed = make(chan error, 1)
	o.attached = make(chan *viiperdevice.Device, 1)
	now := time.Now()
	o.maintain(context.Background(), b, "dualshock4", now)
	if ctx.Err() == nil || b.count != 0 || o.cancel == nil {
		t.Fatal("overlapping creation or missed cancel")
	}
	o.failed <- ctx.Err()
	o.maintain(context.Background(), b, "dualshock4", now)
	if o.cancel != nil || o.output != nil {
		t.Fatal("stale create retained")
	}
	for range 2 {
		o.maintain(context.Background(), b, "dualshock4", now.Add(time.Second))
	}
	if b.count != 1 || o.usbModel() != "dualshock4" {
		t.Fatal("new selection failed")
	}
}
