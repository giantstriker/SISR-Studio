package embedded

import (
	"context"
	"encoding"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
	"testing"
	"time"
)

func TestLocalSwitch(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	client, done, err := start(ctx, nil, "127.0.0.1:0", false)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := client.PingCtx(ctx); err != nil {
		t.Fatal(err)
	}
	bus, err := client.BusCreateCtx(ctx, 0)
	if err != nil {
		t.Fatal(err)
	}
	for _, kind := range []string{"keyboard", "mouse", "unknown", "dualsense"} {
		if _, err := client.DeviceAddCtx(ctx, bus.BusID, kind, nil); err == nil {
			t.Fatalf("unexpected output allowed: %s", kind)
		}
	}
	other, err := client.BusCreateCtx(ctx, 0)
	if err != nil {
		t.Fatal(err)
	}
	for _, m := range []struct {
		kind  string
		input encoding.BinaryMarshaler
	}{
		{"ns2pro", &ns2pro.InputState{}}, {"dualshock4", &dualshock4.InputState{}}, {"xbox360", &xbox360.InputState{}},
	} {
		s, d, err := client.AddDeviceAndConnect(ctx, bus.BusID, m.kind, nil)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := client.DeviceAddCtx(ctx, other.BusID, "xbox360", nil); err == nil {
			t.Fatal("second output accepted")
		}
		if err := s.SetWriteDeadline(time.Now().Add(time.Second)); err != nil {
			t.Fatal(err)
		}
		for range 100 {
			if err := s.WriteBinary(m.input); err != nil {
				t.Fatal(err)
			}
		}
		_ = s.Close()
		if _, err := client.DeviceRemoveCtx(ctx, bus.BusID, d.DevID); err != nil {
			t.Fatal(err)
		}
	}
	cancel()
	select {
	case err := <-done:
		if err != nil {
			t.Fatal(err)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("shutdown timeout")
	}
	if _, err := client.Ping(); err == nil {
		t.Fatal("closed session still accepting input")
	}
}

func TestDualShockDefaultIdle(t *testing.T) {
	d := new(dualshock4.DualShock4)
	if _, ok := d.HandleControl(0x21, 0x0a, 0, 0, 0, nil); !ok {
		t.Fatal("SET_IDLE not acknowledged")
	}
}
