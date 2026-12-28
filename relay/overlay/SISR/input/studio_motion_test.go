//go:build studio

package input

import (
	"context"
	"net"
	"testing"
	"time"

	v "github.com/Alia5/SISR/input/viiperdevice"
	"github.com/Alia5/SISR/sdl"
	"github.com/Alia5/VIIPER/viiperclient"
)

func TestMotionOnlyRequiresOneUnpairedSourceAndLiveSensorPad(t *testing.T) {
	for _, kind := range []v.Type{v.DeviceTypeDualShock4, v.DeviceTypeDualSense, v.DeviceTypeDualSenseEdge, v.DeviceTypeNS1Pro, v.DeviceTypeNS2Pro, v.DeviceTypeXbox360} {
		t.Run(string(kind), func(t *testing.T) {
			client, host := net.Pipe()
			stream, err := viiperclient.NewLocal(pipeEndpoint{client: client}).OpenStream(context.Background(), 1, "1")
			if err != nil {
				t.Fatal(err)
			}
			pad := v.New(stream, &viiperclient.Device{Type: string(kind)}, nil)
			defer pad.Close()
			defer host.Close()
			d := &Device{RealGamepad: new(sdl.Gamepad)}
			var m MotionOnly
			if m.Target(d) != nil || m.Select(nil, pad, true, 1) || m.Select(d, nil, true, 1) || m.Select(d, pad, false, 1) ||
				m.Select(d, pad, true, 0) || m.Select(d, pad, true, 2) || m.Target(d) != nil {
				t.Fatal("accepted disabled or ambiguous source")
			}
			selected := m.Select(d, pad, true, 1)
			if kind == v.DeviceTypeXbox360 {
				if selected || m.Target(d) != nil {
					t.Fatal("Xbox has no IMU")
				}
				return
			}
			if !selected || m.Select(d, pad, true, 1) || m.Target(d) != pad || m.Target(&Device{RealGamepad: d.RealGamepad}) != nil {
				t.Fatal("source identity changed")
			}
			if d.ViiperDevice != nil || d.borrowed != nil || d.SteamVirtualGamepad != nil || d.source.active {
				t.Fatal("motion acquired gamepad authority")
			}
			now := time.Now()
			if m.Fresh(now) {
				t.Fatal("no samples seen")
			}
			m.Published(now)
			if !m.Fresh(now.Add(time.Millisecond)) || m.Fresh(now.Add(150*time.Millisecond)) {
				t.Fatal("stale sample kept alive")
			}
			d.SteamVirtualGamepad = new(sdl.Gamepad)
			if m.Target(d) != nil {
				t.Fatal("collided with a new Steam slot")
			}
			d.SteamVirtualGamepad = nil
			d.ViiperDevice = pad
			if m.Target(d) != nil {
				t.Fatal("collided with a gamepad writer")
			}
			d.ViiperDevice = nil
			d.borrowed = &StudioOutput{Pad: pad}
			if m.Target(d) != nil {
				t.Fatal("borrowed pad")
			}
			d.borrowed = nil
			d.RealGamepad = nil
			if m.Target(d) != nil {
				t.Fatal("disconnected source")
			}
			d.RealGamepad = new(sdl.Gamepad)
			if m.Select(d, pad, true, 2) || m.Fresh(now) || m.Target(d) != nil {
				t.Fatal("not revoked")
			}
			m.Select(d, pad, true, 1)
			if err := pad.Close(); err != nil {
				t.Fatal(err)
			}
			if m.Target(d) != nil || m.Select(d, pad, true, 1) {
				t.Fatal("closed pad")
			}
		})
	}
}

func TestMotionKeepsLiveInputOnlyWhileAllXInputSlotsAreAbsent(t *testing.T) {
	now := time.Now()
	var pair SteamPair
	called := 0
	absent := true
	probe := func() bool { called++; return absent }
	test := func(ms int, empty, unpaired, live, restart bool, calls int) {
		t.Helper()
		if got := pair.restartDue(now.Add(time.Duration(ms)*time.Millisecond), empty, unpaired, live, probe); got != restart || called != calls {
			t.Fatalf("at %d ms restart=%v checks=%d", ms, got, called)
		}
	}
	test(0, false, true, true, false, 0)
	test(600, false, true, true, false, 1)
	test(1799, false, true, true, false, 1)
	test(1800, false, true, true, false, 2)
	absent = false // A slot has appeared or the query is inconclusive.
	test(4300, false, true, true, true, 3)
	test(6800, false, false, true, false, 3)
	test(6800, false, true, false, true, 3)
	test(9300, true, false, true, true, 3)
}

func TestResetStoreClearsOldEnumerationOrder(t *testing.T) {
	store, closeStore, err := NewDeviceStore(nil, false)
	if err != nil {
		t.Fatal(err)
	}
	ds := store.(*deviceStore)
	ds.devices[9] = &Device{}
	ds.deviceIdxOrder = []sdl.GamepadID{9}
	closeStore()
	closeStore()
	if !ds.Empty() || len(ds.deviceIdxOrder) != 0 {
		t.Fatal("old gamepad IDs survived SDL restart")
	}
}
