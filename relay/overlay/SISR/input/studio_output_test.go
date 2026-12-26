//go:build studio

package input

import (
	"bytes"
	"context"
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
