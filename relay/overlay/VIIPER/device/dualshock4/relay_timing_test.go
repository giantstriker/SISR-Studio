package dualshock4

import (
	"context"
	"fmt"
	"sync"
	"testing"
	"testing/synctest"
	"time"

	"github.com/Alia5/VIIPER/device"
	"github.com/Alia5/VIIPER/usbip"
)

func relayPad(t *testing.T, source bool) *DualShock4 {
	t.Helper()
	var opts *device.CreateOptions
	if source {
		opts = &device.CreateOptions{DeviceSpecific: fmt.Sprintf(`{"serial_number":%q}`, MappedSourceSerial)}
	}
	d, err := New(opts)
	if err != nil {
		t.Fatal(err)
	}
	if d.mappedSource != source {
		t.Fatal("incorrect controller role")
	}
	if b := readRelay(t, d); b[1] != 128 || b[5] != DPadUSBNeutral {
		t.Fatalf("initial report %x", b)
	}
	return d
}

func readRelay(t *testing.T, d *DualShock4) []byte {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	b := d.HandleTransfer(ctx, 4, usbip.DirIn, nil)
	if len(b) != InputReportSize || b[0] != ReportIDInput || ctx.Err() != nil {
		t.Fatalf("missing interrupt report (ctx %v) %x", ctx.Err(), b)
	}
	return b
}

func TestRelayPollIntervalIsPrivate(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		first := relayPad(t, false)
		relay := relayPad(t, true)
		second := relayPad(t, false)
		for _, d := range []*DualShock4{first, relay, second} {
			var in, out uint8
			for _, iface := range d.GetDescriptor().Interfaces {
				for _, ep := range iface.Endpoints {
					switch ep.BEndpointAddress {
					case EndpointIn:
						in = ep.BInterval
					case EndpointOut:
						out = ep.BInterval
					}
				}
			}
			want := uint8(4)
			idle := time.Duration(0)
			if d == relay {
				want = 1
				idle = 4 * time.Millisecond
			}
			if in != want || out != 4 || d.IdleReportInterval(4) != idle || d.IdleReportInterval(3) != 0 {
				t.Fatalf("input=%d output=%d idle=%v, relay=%v", in, out, d.IdleReportInterval(4), d == relay)
			}
		}
	})
}

func TestRelayFollowsHardwareWithoutTimerDrift(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		d := relayPad(t, true)
		start := time.Now()
		for i := 1; i <= 1000; i++ {
			due := start.Add(time.Duration(i) * time.Millisecond)
			if i%2 != 0 {
				due = due.Add(350 * time.Microsecond)
			}
			time.Sleep(time.Until(due))
			v := InputState{GyroX: 1, LX: int8(i)}
			d.UpdateInputState(&v)
			v.LX++ // The device must own its snapshot after Update returns.
			b := readRelay(t, d)
			if b[1] != byte(i+128) || !time.Now().Equal(due) {
				t.Fatalf("sample %d arrived %v late (LX %d)", i, time.Since(due), b[1])
			}
		}
		out := relayPad(t, false)
		now := time.Now()
		out.UpdateInputState(&InputState{GyroX: 1})
		readRelay(t, out)
		if time.Since(now) != time.Millisecond {
			t.Fatal("ordinary DS4 output lost its strict interval")
		}
	})
}

func TestRelayBurstBoundAfterIdle(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		d := relayPad(t, true)
		time.Sleep(time.Minute)
		start := time.Now()
		for i := 1; i <= 128; i++ {
			d.UpdateInputState(&InputState{GyroZ: int16(i)})
			readRelay(t, d)
		}
		// Two jitter slots at most, even after a full minute without reports.
		if elapsed := time.Since(start); elapsed < 125*time.Millisecond || elapsed > 127*time.Millisecond {
			t.Fatalf("unbounded burst or unexpected extra wait: %v", elapsed)
		}
	})
}

func TestRelayDigitalEdgesDoNotAccumulateMotion(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		d := relayPad(t, true)
		time.Sleep(4 * time.Millisecond)
		v := InputState{Buttons: ButtonCross, DPad: DPadRight, Touch1Active: true}
		d.UpdateInputState(&v)
		v.LX = 9
		d.UpdateInputState(&v)
		d.UpdateInputState(&InputState{LX: 42})
		down, up := readRelay(t, d), readRelay(t, d)
		if down[1] != 137 || down[5] != byte(ButtonCross)|DPadUSBRight || down[35]&TouchInactiveMask != 0 ||
			up[1] != 170 || up[5] != DPadUSBNeutral || up[35]&TouchInactiveMask == 0 || d.pending {
			t.Fatalf("short tap or release lost %x -> %x", down, up)
		}
		// Don't replay a stale held button after a host stall.
		d.UpdateInputState(&v)
		time.Sleep(3 * time.Millisecond)
		d.UpdateInputState(&InputState{})
		if b := readRelay(t, d); b[5] != DPadUSBNeutral || d.pending {
			t.Fatalf("replayed an old edge %x", b)
		}
		for i := 1; i <= 50; i++ {
			d.UpdateInputState(&InputState{LX: int8(i), GyroY: 1})
		}
		if b := readRelay(t, d); b[1] != 178 || d.pending || len(d.inputCh) != 0 {
			t.Fatal("motion backlog")
		}
	})
}

func TestRelayCancelledReadPreservesTheNotification(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		for _, timeout := range []bool{false, true} {
			d := relayPad(t, true)
			d.nextReport = time.Now().Add(900 * time.Microsecond)
			d.UpdateInputState(&InputState{LX: 1})
			var ctx context.Context
			var cancel context.CancelFunc
			if timeout {
				ctx, cancel = context.WithTimeout(context.Background(), 100*time.Microsecond)
			} else {
				ctx, cancel = context.WithCancel(context.Background())
			}
			done := make(chan []byte, 1)
			go func() { done <- d.HandleTransfer(ctx, 4, usbip.DirIn, nil) }()
			synctest.Wait()
			if len(d.inputCh) != 0 || !d.pending {
				t.Fatal("transfer did not reserve the notification")
			}
			d.UpdateInputState(&InputState{LX: 2})
			if timeout {
				time.Sleep(200 * time.Microsecond)
			}
			cancel()
			if b := <-done; b != nil || len(d.inputCh) != 1 || !d.pending {
				t.Fatalf("cancelled read consumed data: %x", b)
			}
			if b := readRelay(t, d); b[1] != 130 || d.pending {
				t.Fatalf("missing latest state %x", b)
			}
		}
	})
}

func TestRelayIdleAndGyroPolicy(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		d := relayPad(t, true)
		d.UpdateInputState(nil)
		d.UpdateInputState(NewInputState())
		if d.pending {
			t.Fatal("unmodified idle report woke host early")
		}
		ctx, cancel := context.WithTimeout(context.Background(), 4*time.Millisecond)
		b := d.HandleTransfer(ctx, 4, usbip.DirIn, nil)
		cancel()
		if len(b) != InputReportSize || b[1] != 128 || d.pending {
			t.Fatal("bad idle keepalive")
		}
		time.Sleep(4 * time.Millisecond)
		d.UpdateInputState(NewInputState())
		readRelay(t, d)
		for range 2 {
			d.UpdateInputState(&InputState{GyroX: 99})
			if b := readRelay(t, d); b[13] != 99 {
				t.Fatal("identical gyro sample was suppressed")
			}
		}
	})
}

func TestRelayWritersNeverNeedAHost(t *testing.T) {
	d := relayPad(t, true)
	var wg sync.WaitGroup
	for i := 0; i < 4; i++ {
		wg.Go(func() {
			for j := 0; j < 512; j++ {
				d.UpdateInputState(&InputState{LX: int8(j + i), GyroX: 1})
			}
		})
	}
	done := make(chan struct{})
	go func() { wg.Wait(); close(done) }()
	select {
	case <-done:
	case <-time.After(3 * time.Second):
		t.Fatal("producers blocked on a stalled host")
	}
	d.UpdateInputState(&InputState{LX: 37})
	if len(d.inputCh) != 1 || !d.pending {
		t.Fatal("expected one notification for the latest state")
	}
	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	if b := d.HandleTransfer(ctx, 4, usbip.DirIn, nil); len(b) != 64 || b[1] != 165 || d.pending {
		t.Fatalf("wrong final state %x", b)
	}
}
