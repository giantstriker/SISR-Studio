//go:build studio

package viiperdevice

import (
	"bufio"
	"bytes"
	"context"
	"encoding"
	"testing"

	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/usbip"
)

func testPad(t *testing.T) *Device {
	t.Helper()
	ctx, cancel := context.WithCancel(context.Background())
	d := &Device{DeviceCtx: ctx, deviceCtxCancel: cancel, done: make(chan struct{})}
	t.Cleanup(func() { _ = d.Close() })
	return d
}

func TestEdgeFinalReleaseSurvivesBackpressure(t *testing.T) {
	d := testPad(t)
	d.stateChan = make(chan queuedState, 2)
	s := dualsense.NewInputState()
	d.state = s
	s.Buttons = dualsense.ButtonEdgeL4
	d.QueueStateSend()
	s.Buttons |= dualsense.ButtonEdgeRFn
	d.QueueStateSend()
	s.Buttons = 0
	d.QueueStateSend()
	if len(d.stateChan) != cap(d.stateChan) {
		t.Fatal("expected bounded output queue")
	}
	for _, want := range []uint32{dualsense.ButtonEdgeL4 | dualsense.ButtonEdgeRFn, 0} {
		var got dualsense.InputState
		if err := got.UnmarshalBinary((<-d.stateChan).data); err != nil || got.Buttons != want {
			t.Fatalf("pending Edge report = %x, want %x: %v", got.Buttons, want, err)
		}
	}
}

func TestStudioRumbleTransfers(t *testing.T) {
	// Use real VIIPER USB output decoders and SISR's reverse stream codecs.
	x, err := xbox360.New(nil)
	if err != nil {
		t.Fatal(err)
	}
	ps, err := dualshock4.New(nil)
	if err != nil {
		t.Fatal(err)
	}
	ns, err := ns2pro.New(nil)
	if err != nil {
		t.Fatal(err)
	}

	d := testPad(t)
	var last uint64
	type decoder func(*bufio.Reader) (encoding.BinaryUnmarshaler, error)
	receive := func(frame encoding.BinaryMarshaler, decode decoder) {
		t.Helper()
		wire, err := frame.MarshalBinary()
		if err != nil {
			t.Fatal(err)
		}
		r := bufio.NewReader(bytes.NewReader(wire))
		v, err := decode(r)
		if err != nil || r.Buffered() != 0 {
			t.Fatalf("feedback frame %T: %v", frame, err)
		}
		last = d.CaptureRumble(v)
	}
	x.SetRumbleCallback(func(v xbox360.XRumbleState) { receive(&v, readXbox360Feedback) })
	ps.SetOutputCallback(func(v dualshock4.OutputState) { receive(&v, readDualShock4Feedback) })
	defer ns.SetOutputCallback(func(v ns2pro.OutputState) { receive(&v, readNS2ProFeedback) })()
	check := func(strong, weak byte, previous uint64) {
		t.Helper()
		if last>>16 <= previous>>16 || byte(last) != strong || byte(last>>8) != weak || d.RumblePacket() != last {
			t.Fatalf("previous=%x got=%x expected strong=%d weak=%d", previous, last, strong, weak)
		}
	}
	ctx := context.Background()
	x.HandleTransfer(ctx, 1, usbip.DirOut, []byte{0, 8, 0, 0x4f, 0x88, 0, 0, 0})
	check(0x4f, 0x88, 0)
	prev := last
	x.HandleTransfer(ctx, 1, usbip.DirOut, []byte{1, 3, 2})
	if d.RumblePacket() != prev {
		t.Fatal("Xbox LED overwrote rumble")
	}
	ps.HandleTransfer(ctx, 3, usbip.DirOut, []byte{5, 3, 0, 0, 12, 220, 1, 2, 3, 0, 0})
	check(220, 12, prev)
	prev = last
	ps.HandleTransfer(ctx, 3, usbip.DirOut, []byte{5, 2, 0, 0, 56, 65, 1, 2, 3, 0, 0})
	if last != 0 || d.RumblePacket() != prev {
		t.Fatal("DS4 LED-only message changed motors")
	}
	for _, factory := range []func() (*dualsense.DualSense, error){
		func() (*dualsense.DualSense, error) { return dualsense.New(nil) },
		func() (*dualsense.DualSense, error) { return dualsense.NewEdge(nil) },
	} {
		pad, err := factory()
		if err != nil {
			t.Fatal(err)
		}
		pad.SetOutputCallback(func(v dualsense.OutputState) { receive(&v, readDualSenseFeedback) })
		for _, flags := range [][2]byte{{3, 0}, {2, 4}} {
			out := make([]byte, 48)
			out[0], out[1], out[39] = 2, flags[0], flags[1]
			out[3], out[4] = 17, 169
			pad.HandleTransfer(ctx, 3, usbip.DirOut, out)
			check(169, 17, prev)
			prev = last
			out[3], out[4] = 0, 0
			pad.HandleTransfer(ctx, 3, usbip.DirOut, out)
			check(0, 0, prev)
			prev = last
		}
	}
	nsPacket := make([]byte, 64)
	nsPacket[0] = 2
	// Two independent actuators. Left carries 10-bit bass 453 and right
	// carries 10-bit treble 226. Neither sequence number is an amplitude.
	copy(nsPacket[1:], []byte{0x5f, 0x87, 0x01, 0x20, 0x51, 0x71})
	copy(nsPacket[17:], []byte{0x5e, 0x87, 0x89, 0x23, 0x11, 0x00})
	ns.HandleTransfer(ctx, 1, usbip.DirOut, nsPacket)
	check(255, 127, prev)
	prev = last
	if d.CaptureRumble(&ns2pro.OutputState{Flags: ns2pro.OutputFlagLED}) != 0 || d.RumblePacket() != prev {
		t.Fatal("NS LED-only message changed motors")
	}
	nsPacket[1] = 0x13
	ns.HandleTransfer(ctx, 1, usbip.DirOut, nsPacket)
	if last != 0 || d.RumblePacket() != prev {
		t.Fatal("unsupported rumble encoding accepted")
	}
	clear(nsPacket[1:])
	copy(nsPacket[1:], []byte{0x52, 0x87, 1, 0x20, 0x11, 0})
	ns.HandleTransfer(ctx, 1, usbip.DirOut, nsPacket)
	check(0, 0, prev)
	prev = last
	ns.HandleTransfer(ctx, 1, usbip.DirOut, nsPacket)
	check(0, 0, prev)
}

func TestStudioSwitchRumbleAllLevels(t *testing.T) {
	// Mirror the SDL Switch 2 driver's wire encoding at the host boundary.
	for strong := 0; strong <= 255; strong++ {
		weak := 255 - strong
		lo, hi := strong*29000/255, weak*29000/255
		report := [16]byte{0x50 | byte(strong&15), 0x87, byte(hi>>4)&0xfc | 1, byte(hi>>12) | 0x20, byte(lo)&0xc0 | 0x11, byte(lo >> 8)}
		gotStrong, gotWeak, ok := switchMotors(report)
		if !ok || gotStrong != byte(strong) || gotWeak != byte(weak) {
			t.Fatalf("input %d,%d returned %d,%d", strong, weak, gotStrong, gotWeak)
		}
	}
	if s, w, ok := switchMotors([16]byte{0x5f, 0xff, 0xff, 0xff, 0xff, 0xff}); !ok || s != 255 || w != 255 {
		t.Fatalf("saturation failed: %d,%d", s, w)
	}
}

func TestStudioRumbleReleaseAndRebind(t *testing.T) {
	a, b := testPad(t), testPad(t)
	var empty *Device
	if empty.RumblePacket() != 0 || a.RumblePacket() != 0 {
		t.Fatal("nonempty initial snapshot")
	}
	v := &xbox360.XRumbleState{LeftMotor: 125, RightMotor: 248}
	first := a.CaptureRumble(v)
	second := a.CaptureRumble(v)
	if first == 0 || first>>16 >= second>>16 || second != a.RumblePacket() || b.RumblePacket() != 0 {
		t.Fatal("repeat or isolation failed")
	}
	if err := a.Close(); err != nil {
		t.Fatal(err)
	}
	rebound := b.CaptureRumble(v)
	if rebound>>16 <= second>>16 || a.RumblePacket() != 0 || a.CaptureRumble(v) != 0 || b.RumblePacket() != rebound {
		t.Fatal("old feedback survived disconnect or overwrote a new stream")
	}
	stop := b.CaptureRumble(&xbox360.XRumbleState{})
	if stop>>16 <= rebound>>16 || uint16(stop) != 0 {
		t.Fatal("missing stop event")
	}
}

func TestPro1Feedback(t *testing.T) {
	x := &ns2pro.OutputState{Flags: ns2pro.OutputFlagRumble}
	x.LeftRumble = [16]byte{0, 1, 0xc0, 0x59}
	x.RightRumble = [16]byte{0, 81, 0x40, 0x40}
	if l, r, ok := pro1Motors(x); !ok || l != 130 || r != 102 {
		t.Fatal(l, r, ok)
	}
	x.LeftRumble = [16]byte{0, 1, 64, 64}
	x.RightRumble = x.LeftRumble
	if l, r, ok := pro1Motors(x); !ok || l != 0 || r != 0 {
		t.Fatal(l, r, ok)
	}
}
