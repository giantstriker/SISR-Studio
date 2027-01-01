package xbox360

import (
	"bytes"
	"context"
	"fmt"
	"github.com/Alia5/VIIPER/device"
	"github.com/Alia5/VIIPER/usbip"
	"testing"
	"time"
)

func TestStudioBurstAndStall(t *testing.T) {
	x, err := New(nil)
	if err != nil {
		t.Fatal(err)
	}
	if x.descriptor.Interfaces[0].Endpoints[0].BInterval != 1 || x.StudioIdleInterval(1, time.Millisecond) != 8*time.Millisecond {
		t.Fatal("output timing")
	}
	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	check := func(lx int16) {
		want := InputState{LX: lx}
		if !bytes.Equal(x.HandleTransfer(ctx, 1, usbip.DirIn, nil), want.BuildReport()) {
			t.Fatalf("expected LX %d", lx)
		}
	}
	check(0)
	for i := int16(1); i <= 3; i++ {
		x.UpdateInputState(InputState{LX: i})
	}
	if len(x.inputCh) != 2 {
		t.Fatal("burst not bounded")
	}
	first := <-x.inputCh
	if first.state.LX != 2 {
		t.Fatal("wrong sample evicted")
	}
	check(3)
	x.inputCh <- pendingInput{InputState{LX: 123}, time.Now().Add(-time.Second)}
	x.UpdateInputState(InputState{})
	check(0)
	if len(x.inputCh) != 0 {
		t.Fatal("release still queued")
	}
	x.UpdateInputState(InputState{LX: 4})
	check(4)
	cancel()
	if x.HandleTransfer(ctx, 1, usbip.DirIn, nil) != nil {
		t.Fatal("cancelled")
	}
}
func TestStudioRelayUnchanged(t *testing.T) {
	x, err := New(&device.CreateOptions{DeviceSpecific: fmt.Sprintf(`{"serial_number":%q}`, device.StudioRelaySerial)})
	if err != nil {
		t.Fatal(err)
	}
	if cap(x.inputCh) != 1 || x.descriptor.Interfaces[0].Endpoints[0].BInterval != 4 || x.StudioIdleInterval(1, 4*time.Millisecond) != 4*time.Millisecond {
		t.Fatal("relay timing")
	}
}
