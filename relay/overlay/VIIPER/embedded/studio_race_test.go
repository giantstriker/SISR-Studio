package embedded

import (
	"context"
	"sync"
	"testing"
	"time"

	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns1pro"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/usbip"
)

// The API's input reader, host input poll and control endpoints can run
// concurrently even though only one virtual pad exists at a time.
func TestStudioConcurrentTransfers(t *testing.T) {
	ds, err := dualshock4.New(nil)
	if err != nil {
		t.Fatal(err)
	}
	ns, err := ns1pro.New(nil)
	if err != nil {
		t.Fatal(err)
	}
	xbox, err := xbox360.New(nil)
	if err != nil {
		t.Fatal(err)
	}
	var workers sync.WaitGroup
	state := dualshock4.NewInputState()
	nstate := ns2pro.NewInputState()
	workers.Go(func() {
		for range 128 {
			ds.SetOutputCallback(func(dualshock4.OutputState) {})
			xbox.SetRumbleCallback(func(xbox360.XRumbleState) {})
			ds.UpdateInputState(state)
			ns.UpdateInputState(nstate)
			ds.HandleControl(0x21, 9, 0x03a0, 0, 2, []byte{0xa0, 1})
			ds.HandleControl(0x21, 9, 0x0308, 0, 4, []byte{8, 2, 3, 4})
		}
	})
	workers.Go(func() {
		for range 128 {
			ds.HandleControl(0xa1, 1, 0x03a4, 0, 64, nil)
			ds.HandleControl(0xa1, 1, 0x0311, 0, 4, nil)
			ds.HandleControl(0x21, 9, 0x0205, 0, 11, []byte{5, 1, 0, 0, 4, 5, 0, 0, 0, 0, 0})
			ds.HandleTransfer(context.Background(), 3, usbip.DirOut, []byte{5, 1, 0, 0, 4, 5, 0, 0, 0, 0, 0})
			xbox.HandleTransfer(context.Background(), 1, usbip.DirOut, []byte{0, 8, 0, 1, 2, 0, 0, 0})
		}
	})
	workers.Go(func() {
		for range 4 {
			ctx, cancel := context.WithTimeout(context.Background(), 3*time.Millisecond)
			ds.HandleTransfer(ctx, 4, usbip.DirIn, nil)
			ns.HandleTransfer(ctx, 1, usbip.DirIn, nil)
			cancel()
		}
	})
	workers.Wait()
	delivered := make(chan int, 1)
	go func() {
		count := 0
		ds.SetOutputCallback(func(state dualshock4.OutputState) {
			if state.RumbleLarge == 5 && state.RumbleSmall == 4 {
				count++
			}
			ds.SetOutputCallback(nil)
		})
		xbox.SetRumbleCallback(func(state xbox360.XRumbleState) {
			if state.LeftMotor == 1 && state.RightMotor == 2 {
				count++
			}
			xbox.SetRumbleCallback(nil)
		})
		ds.HandleControl(0x21, 9, 0x0205, 0, 11, []byte{5, 1, 0, 0, 4, 5, 0, 0, 0, 0, 0})
		xbox.HandleTransfer(context.Background(), 1, usbip.DirOut, []byte{0, 8, 0, 1, 2, 0, 0, 0})
		delivered <- count
	}()
	select {
	case count := <-delivered:
		if count != 2 {
			t.Fatalf("wrong feedback delivery count: %d", count)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("feedback handler could not clear its own callback")
	}
}
