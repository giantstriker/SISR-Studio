//go:build studio

package input

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"io"
	"net"
	"testing"
	"time"

	"github.com/Alia5/SISR/input/viiperdevice"
	"github.com/Alia5/SISR/sdl"
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/viiperclient"
)

type pipeEndpoint struct {
	viiperclient.LocalEndpoint
	client net.Conn
}

func TestHotplugRefreshIsBoundedAndNeverDisablesHID(t *testing.T) {
	var p SteamPair
	now := time.Now()
	if !p.rescanDue(now) || p.rescanDue(now.Add(time.Second)) || !p.rescanDue(now.Add(1500*time.Millisecond)) {
		t.Fatal("unexpected rescan interval")
	}
	previous := "1"
	for range 4 {
		called := false
		err := refreshHID(previous, func(key sdl.Hint, value string) error {
			called = true
			if key != sdl.HintJoystickHIDAPI || value == previous || (value != "1" && value != "true") {
				t.Fatal("must notify HID without turning it off")
			}
			previous = value
			return nil
		})
		if err != nil || !called {
			t.Fatal("HID invalidation failed")
		}
	}
}

func (p pipeEndpoint) Open(context.Context, uint32, string) (net.Conn, error) { return p.client, nil }

func TestVerifiedPairBorrowsAndReleasesTheSameController(t *testing.T) {
	client, host := net.Pipe()
	defer host.Close()
	stream, err := viiperclient.NewLocal(pipeEndpoint{client: client}).OpenStream(context.Background(), 1, "1")
	if err != nil {
		t.Fatal(err)
	}
	vd := viiperdevice.New(stream, &viiperclient.Device{Type: "xbox360"}, nil)
	out := NewStudioOutput(vd)
	defer out.Close()
	check := func(s *xbox360.InputState) {
		t.Helper()
		_ = host.SetReadDeadline(time.Now().Add(2 * time.Second))
		want, _ := s.MarshalBinary()
		got := make([]byte, len(want))
		if _, err := io.ReadFull(host, got); err != nil || !bytes.Equal(got, want) {
			t.Fatalf("got %x want %x: %v", got, want, err)
		}
	}
	check(xbox360.NewInputState())
	d := &Device{RealGamepad: new(sdl.Gamepad), SteamVirtualGamepad: new(sdl.Gamepad)}
	if out.Bind(d) {
		t.Fatal("accepted unverified pair")
	}
	d.source.active = true
	if !out.Bind(d) {
		t.Fatal("failed to attach verified device")
	}
	pressed := &xbox360.InputState{Buttons: 1}
	*vd.State() = pressed
	vd.QueueStateSend()
	check(pressed)
	vd.CaptureRumble(&xbox360.XRumbleState{LeftMotor: 128})
	other := &Device{RealGamepad: new(sdl.Gamepad), SteamVirtualGamepad: new(sdl.Gamepad)}
	other.source.active = true
	if out.Bind(other) {
		t.Fatal("second concurrent writer")
	}
	d.SteamVirtualGamepad = nil
	if d.CheckOutputSource() || d.ViiperDevice != nil || vd.IsClosed() || vd.RumblePacket() != 0 {
		t.Fatal("loss failed to retain a neutral controller")
	}
	check(xbox360.NewInputState())
	if out.Bind(d) || !out.Bind(other) || other.ViiperDevice != vd {
		t.Fatal("replacement verification failed")
	}
	out.Close()
	if !vd.IsClosed() || other.ViiperDevice != nil {
		t.Fatal("output leaked after shutdown")
	}
}

func TestRevalidationOnlyReplacesStaleSteamHandleWithPhysicalProof(t *testing.T) {
	now := time.Now()
	valid := false
	id := modelID{0x54c, 0x9cc}
	b := sourceBinding{path: "pad", model: id, handle: 72, active: true, check: func(s string) bool { return valid && s == "pad" }}
	if b.revalidate(now, b.path, id) {
		t.Fatal("replaced live handle")
	}
	b.active = false
	if b.revalidate(now, b.path, id) || b.handle != 72 {
		t.Fatal("missing physical proof")
	}
	valid = true
	now = now.Add(time.Second)
	if b.revalidate(now, "other", id) || b.revalidate(now, b.path, modelID{1, 2}) || b.handle != 72 {
		t.Fatal("changed source accepted")
	}
	if !b.revalidate(now, b.path, id) || b.allows(id, 0) || !b.allows(id, 98) {
		t.Fatal("verified source failed to remap")
	}
}

type pendingEndpoint struct {
	viiperclient.LocalEndpoint
	failOpen bool
	opened   chan struct{}
	removed  chan struct{}
	peer     net.Conn
}

func (p *pendingEndpoint) Call(ctx context.Context, path, body string) (string, error) {
	switch path {
	case "bus/create":
		return "{\"busId\":7}", nil
	case "bus/7/add":
		return "{\"busId\":7,\"devId\":\"2\",\"type\":\"xbox360\"}", nil
	case "bus/7/remove":
		if body == "2" && ctx.Err() == nil {
			close(p.removed)
			return "{\"busId\":7,\"devId\":\"2\"}", nil
		}
	}
	return "", fmt.Errorf("unexpected request %q %q", path, body)
}
func (p *pendingEndpoint) Open(ctx context.Context, id uint32, key string) (net.Conn, error) {
	defer close(p.opened)
	if p.failOpen {
		return nil, context.Canceled
	}
	client, peer := net.Pipe()
	p.peer = peer
	return client, nil
}

func TestStudioCreationReleasesAbandonedDevice(t *testing.T) {
	for _, failure := range []bool{true, false} {
		t.Run(map[bool]string{true: "failed_open", false: "canceled_before_handoff"}[failure], func(t *testing.T) {
			p := &pendingEndpoint{failOpen: failure, opened: make(chan struct{}), removed: make(chan struct{})}
			v := &viiperBridge{client: viiperclient.NewLocal(p), scheduled: map[sdl.GamepadID]*createDeviceEntry{}}
			v.embeddedServer.Store(true)
			ctx, cancel := context.WithCancel(context.Background())
			defer cancel()
			pads, errors := v.CreateDevice(ctx, 0, "xbox360")
			select {
			case <-p.opened:
			case <-time.After(time.Second):
				t.Fatal("creation never reached open")
			}
			if !failure {
				defer p.peer.Close()
				// Simulate a result queued just before the SDL consumer leaves.
				if cap(pads) > 0 {
					until := time.Now().Add(time.Second)
					for len(pads) == 0 && time.Now().Before(until) {
						time.Sleep(time.Millisecond)
					}
				}
				cancel()
			}
			select {
			case err := <-errors:
				if err == nil {
					t.Fatal("abandoned device reported success")
				}
			case <-time.After(time.Second):
				select {
				case pad := <-pads:
					_ = pad.Close()
				default:
				}
				t.Fatal("abandoned creation did not finish")
			}
			select {
			case <-p.removed:
			default:
				t.Fatal("device export survived failure")
			}
			if !failure {
				_ = p.peer.SetReadDeadline(time.Now().Add(time.Second))
				if _, err := p.peer.Read(make([]byte, 1)); err != io.EOF {
					t.Fatalf("leaked input pipe: %v", err)
				}
			}
		})
	}
}

func TestStudioDeviceSurvivesSuccessfulCreateCancellation(t *testing.T) {
	p := &pendingEndpoint{opened: make(chan struct{}), removed: make(chan struct{})}
	v := &viiperBridge{client: viiperclient.NewLocal(p), scheduled: map[sdl.GamepadID]*createDeviceEntry{}}
	v.embeddedServer.Store(true)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	pads, errors := v.CreateDevice(ctx, 0, "xbox360")
	select {
	case pad := <-pads:
		defer p.peer.Close()
		cancel() // completion releases only the creation timeout
		if pad.IsClosed() {
			t.Fatal("controller was closed despite successful handoff")
		}
		if err := pad.Close(); err != nil {
			t.Fatal(err)
		}
		select {
		case <-p.removed:
		default:
			t.Fatal("owner failed to release")
		}
	case err := <-errors:
		t.Fatal(err)
	case <-time.After(time.Second):
		t.Fatal("handoff timeout")
	}
}

func TestStudioShutdownJoinsUnclaimedCreate(t *testing.T) {
	p := &pendingEndpoint{opened: make(chan struct{}), removed: make(chan struct{})}
	stop := make(chan struct{})
	done := make(chan error, 1)
	v := &viiperBridge{client: viiperclient.NewLocal(p), scheduled: map[sdl.GamepadID]*createDeviceEntry{}, shutdown: stop, embeddedDone: done}
	v.embeddedServer.Store(true)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	_, errs := v.CreateDevice(ctx, 0, "xbox360")
	select {
	case <-p.opened:
		defer p.peer.Close()
	case <-time.After(time.Second):
		t.Fatal("missing control pipe")
	}
	close(stop)
	done <- nil
	if err := v.WaitForShutdown(); err != nil {
		t.Fatal(err)
	}
	if v.IsCreateDeviceScheduled(0) || len(errs) != 1 || <-errs != context.Canceled {
		t.Fatal("creator survived shutdown")
	}
	select {
	case <-p.removed:
		t.Fatal("late remove reached stopped session")
	default:
	}
	_, errs = v.CreateDevice(context.Background(), 0, "dualsense")
	if len(errs) != 1 || <-errs != context.Canceled {
		t.Fatal("creation accepted after shutdown")
	}
	_ = p.peer.SetReadDeadline(time.Now().Add(time.Second))
	if _, err := p.peer.Read(make([]byte, 1)); err != io.EOF {
		t.Fatalf("shutdown left a pipe open: %v", err)
	}
}

func TestShutdownWarningKeepsBothOwnershipBarriers(t *testing.T) {
	for _, delayBus := range []bool{true, false} {
		t.Run(map[bool]string{true: "usb", false: "creator"}[delayBus], func(t *testing.T) {
			bus := make(chan error)
			owner := make(chan struct{})
			slow := make(chan time.Time)
			released := make(chan error, 1)
			detach := errors.New("late detach failure")
			v := &viiperBridge{embeddedDone: bus, creationsDone: owner}
			go func() { released <- v.awaitRelease(slow) }()
			if !delayBus {
				// An unbuffered send records that the bus phase has finished.
				select {
				case bus <- detach:
				case <-time.After(time.Second):
					t.Fatal("bus receipt not consumed")
				}
			}
			select {
			case slow <- time.Now():
			case <-time.After(time.Second):
				t.Fatal("missing shutdown timer")
			}
			select {
			case err := <-released:
				t.Fatalf("shutdown warning released owner: %v", err)
			default:
			}
			if delayBus {
				select {
				case bus <- detach:
				case <-time.After(time.Second):
					t.Fatal("late bus receipt not consumed")
				}
			}
			select {
			case owner <- struct{}{}:
			case <-time.After(time.Second):
				t.Fatal("ownership of an outstanding creation was not retained")
			}
			select {
			case err := <-released:
				if !errors.Is(err, detach) {
					t.Fatalf("late bus error lost: %v", err)
				}
			case <-time.After(time.Second):
				t.Fatal("shutdown did not finish with both owners released")
			}
		})
	}
}

func TestFailedStartAndRepeatedShutdownReleaseOnce(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	detach := errors.New("USB cleanup failed")
	bus := make(chan error, 1)
	v := &viiperBridge{embeddedDone: bus, stopEmbedded: cancel, shutdown: ctx.Done()}
	v.embeddedServer.Store(true)
	released := make(chan error, 2)
	for range 2 {
		go func() { released <- v.WaitForShutdown() }()
	}
	select {
	case <-ctx.Done():
	case <-time.After(time.Second):
		t.Fatal("startup rollback did not cancel its own server")
	}
	bus <- detach
	for range 2 {
		select {
		case err := <-released:
			if !errors.Is(err, detach) || !errors.Is(err, ErrOutputRelease) {
				t.Fatalf("unexpected shutdown result %v", err)
			}
		case <-time.After(time.Second):
			t.Fatal("second observer deadlocked")
		}
	}
}
