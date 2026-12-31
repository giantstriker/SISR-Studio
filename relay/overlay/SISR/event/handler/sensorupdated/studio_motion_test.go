//go:build studio

package sensorupdated

import (
	"bytes"
	"context"
	"io"
	"math"
	"net"
	"testing"
	"time"

	"github.com/Alia5/SISR/cmd"
	"github.com/Alia5/SISR/config"
	"github.com/Alia5/SISR/input"
	v "github.com/Alia5/SISR/input/viiperdevice"
	"github.com/Alia5/SISR/sdl"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/viiperclient"
)

func TestGordonSixAxes(t *testing.T) {
	host, client := net.Pipe()
	stream, err := viiperclient.NewLocal(motionPipe{stream: client}).OpenStream(context.Background(), 1, "1")
	if err != nil {
		t.Fatal(err)
	}
	pad := v.New(stream, &viiperclient.Device{Type: "dualshock4"}, nil)
	defer pad.Close()
	defer host.Close()
	if !GordonMotion(pad, [6]int16{1024, -2048, 4096, 1024, -2048, 4096}) {
		t.Fatal("not forwarded")
	}
	s := (*pad.State()).(*dualshock4.InputState)
	if s.GyroX != 1000 || s.GyroY != 4000 || s.GyroZ != -2000 || s.AccelX != 512 || s.AccelY != 2048 || s.AccelZ != 1024 {
		t.Fatalf("wrong axes %+v", s)
	}
}

type motionStore struct {
	input.DeviceStore
	device *input.Device
}

func (s *motionStore) DeviceForID(sdl.GamepadID) (*input.Device, bool) { return s.device, true }

type motionPipe struct {
	viiperclient.LocalEndpoint
	stream net.Conn
}

func (p motionPipe) Open(context.Context, uint32, string) (net.Conn, error) { return p.stream, nil }

// Exercise the real event handler, serializer and stream writer. No slot or
// button events are available to flush the queue in a keyboard-only layout.
func TestUnpairedDS4ForwardsOnlyMotion(t *testing.T) {
	for _, immediate := range []bool{true, false} {
		t.Run(map[bool]string{true: "immediate", false: "deferred"}[immediate], func(t *testing.T) {
			ctx := context.Background()
			host, client := net.Pipe()
			stream, err := viiperclient.NewLocal(motionPipe{stream: client}).OpenStream(ctx, 1, "1")
			if err != nil {
				t.Fatal(err)
			}
			pad := v.New(stream, &viiperclient.Device{Type: "dualshock4"}, nil)
			defer pad.Close()
			defer host.Close()
			d := &input.Device{RealGamepad: new(sdl.Gamepad)}
			store := &motionStore{device: d}
			c := &cmd.SISRContext{SingleOutput: true, DeviceStore: store, Config: &cmd.SessionConfig{ControllerEmulation: &config.ControllerEmulation{GyroPassthrough: true, ImmediateSensorUpdates: immediate}}}
			send := sensorUpdate(c)
			check := func(s *dualshock4.InputState) {
				t.Helper()
				want, err := s.MarshalBinary()
				if err != nil {
					t.Fatal(err)
				}
				got := make([]byte, len(want))
				_ = host.SetReadDeadline(time.Now().Add(3 * time.Second))
				if _, err = io.ReadFull(host, got); err != nil || !bytes.Equal(got, want) {
					t.Fatalf("got %x want %x err %v", got, want, err)
				}
			}
			pulse := pad.CaptureRumble(&xbox360.XRumbleState{LeftMotor: 188})
			if !c.MotionOnly.Select(d, pad, true, 1) {
				t.Fatal("not selected")
			}
			check(dualshock4.NewInputState())
			g := motionEvent(sdl.SensorTypeGyroscope, 0, 10, 30)
			g.Data0, g.Data1, g.Data2 = math.Pi/2, -math.Pi, math.Pi/4
			a := motionEvent(sdl.SensorTypeAccelerometer, 0, 10, 30)
			a.Data0, a.Data1, a.Data2 = 9.80665, -9.80665/2, 9.80665/4
			// The store can know multiple IDs. An unrelated event must not get through.
			if err := send(ctx, motionEvent(sdl.SensorTypeGyroscope, 99, 10, 30)); err != nil {
				t.Fatal(err)
			}
			if err := send(ctx, &sensorPair{g, a}); err != nil {
				t.Fatal(err)
			}
			want := dualshock4.NewInputState()
			want.GyroX, want.GyroY, want.GyroZ = 1440, -2880, 720
			want.AccelX, want.AccelY, want.AccelZ = 8192, -4096, 2048
			check(want)
			var trace [v.OutputBufferSize]byte
			if pad.ReadOutput(trace[:], 0) != 24 || trace[2]&1 != 0 || d.SteamVirtualGamepad != nil || d.ViiperDevice != nil {
				t.Fatal("motion granted a mapping")
			}
			// Reject an old SDL event between a source change and a reconnect.
			c.MotionOnly.Select(nil, nil, false, 0)
			check(dualshock4.NewInputState())
			if err := send(ctx, &sensorPair{g, a}); err != nil {
				t.Fatal(err)
			}
			if got, err := (*pad.State()).MarshalBinary(); err != nil {
				t.Fatal(err)
			} else if neutral, _ := dualshock4.NewInputState().MarshalBinary(); !bytes.Equal(got, neutral) {
				t.Fatal("stale sample after unplug")
			}
			if pulse == 0 || pad.RumblePacket() != pulse {
				t.Fatal("motion reset motor feedback")
			}
		})
	}
}
