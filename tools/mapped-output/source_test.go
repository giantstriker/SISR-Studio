package main

import (
	"bytes"
	"context"
	"errors"
	"testing"
	"testing/synctest"
	"time"

	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/usbip"
)

func pumpRaw(ctx context.Context, frames <-chan rawPacket, lost <-chan error, send func(*dualshock4.InputState) error, idle, timeout time.Duration) (err error) {
	return pumpSource(ctx, frames, lost, func(f [64]byte) error {
		if f[0] == 0 {
			return send(dualshock4.NewInputState())
		}
		return send(rawDS4Frame(f))
	}, idle, timeout)
}

func pressedSourceFrame() [64]byte {
	var b [64]byte
	b[0], b[5], b[35], b[39] = 1, 8|byte(dualshock4.ButtonCross), 0x80, 0x80
	return b
}

func TestSourceTouchPaddingAndOrigin(t *testing.T) {
	frame := pressedSourceFrame()
	frame[7] = 2
	for _, tc := range []struct {
		contacts [8]byte
		active   [2]bool
	}{
		{[8]byte{}, [2]bool{}},
		{[8]byte{4: 0x80}, [2]bool{true, false}},
		{[8]byte{0x80}, [2]bool{false, true}},
		{[8]byte{4: 1, 40, 24, 1}, [2]bool{true, true}},
		{[8]byte{0x80, 0, 0, 0, 1, 40, 24, 1}, [2]bool{false, true}},
		{[8]byte{0x80, 0, 0, 0, 0x81, 40, 24, 1}, [2]bool{}},
	} {
		copy(frame[35:43], tc.contacts[:])
		d := rawDS4Frame(frame)
		if [2]bool{d.Touch1Active, d.Touch2Active} != tc.active ||
			d.Buttons != dualshock4.ButtonCross|dualshock4.ButtonTouchpadClick ||
			d.Touch1X != 0 || d.Touch1Y != 0 {
			t.Fatalf("contacts %x: %+v", tc.contacts, d)
		}
	}
}

func TestSourcePipeReleasesOnEOFAndTruncation(t *testing.T) {
	for _, partial := range []bool{false, true} {
		frame := pressedSourceFrame()
		buf := bytes.NewBuffer(frame[:])
		if partial {
			buf.WriteByte(1)
		}
		var got []dualshock4.InputState
		send := func(v *dualshock4.InputState) error { got = append(got, *v); return nil }
		ctx, cancel := context.WithCancel(context.Background())
		err := pumpRaw(ctx, rawPackets(ctx, buf), nil, send, time.Second, 2*time.Second)
		cancel()
		if (err != nil) != partial || len(got) != 2 || got[0].Buttons != dualshock4.ButtonCross || got[1] != *dualshock4.NewInputState() {
			t.Fatalf("partial=%t err=%v reports=%v", partial, err, got)
		}
	}
}

func TestSourceTimeoutStillClearsHeldInput(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		q := make(chan rawPacket, 1)
		q <- rawPacket{frame: pressedSourceFrame()}
		started := time.Now()
		var at []time.Duration
		var got []dualshock4.InputState
		err := pumpRaw(context.Background(), q, nil, func(v *dualshock4.InputState) error {
			got = append(got, *v)
			at = append(at, time.Since(started))
			return nil
		}, 500*time.Millisecond, 45*time.Second)
		neutral := *dualshock4.NewInputState()
		if err == nil || len(got) != 3 || got[0].Buttons != dualshock4.ButtonCross || got[1] != neutral || got[2] != neutral ||
			at[0] != 0 || at[1] != 500*time.Millisecond || at[2] != 45*time.Second {
			t.Fatalf("idle/exit neutral missing %v at %v: %v", got, at, err)
		}
	})
}

func TestSourceStopAndWriteFailureAttemptNeutral(t *testing.T) {
	fault := errors.New("synthetic failed write")
	for _, failure := range []bool{false, true} {
		ctx, cancel := context.WithCancel(context.Background())
		q := make(chan rawPacket, 1)
		q <- rawPacket{frame: pressedSourceFrame()}
		var got []dualshock4.InputState
		err := pumpRaw(ctx, q, nil, func(v *dualshock4.InputState) error {
			got = append(got, *v)
			if len(got) == 1 {
				if failure {
					return fault
				}
				cancel()
			}
			return nil
		}, time.Second, 2*time.Second)
		cancel()
		if errors.Is(err, fault) != failure || len(got) != 2 || got[1] != *dualshock4.NewInputState() {
			t.Fatalf("failure=%t err=%v reports=%v", failure, err, got)
		}
	}
}

func TestSourceInputOrderUnlinkDoesNotReleaseLaterReads(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		var queue usbip.InputOrder
		first, middle, last := queue.Reserve(), queue.Reserve(), queue.Reserve()
		if !first.Wait(context.Background()) {
			t.Fatal("head not ready")
		}
		next := make(chan bool, 1)
		go func() { defer last.Finish(); next <- last.Wait(context.Background()) }()
		ctx, cancel := context.WithCancel(context.Background())
		gone := make(chan bool, 1)
		go func() { defer middle.Finish(); gone <- middle.Wait(ctx) }()
		synctest.Wait()
		if len(next) != 0 || len(gone) != 0 {
			t.Fatal("read overtook its predecessor")
		}
		cancel()
		synctest.Wait()
		if len(gone) != 1 || <-gone || len(next) != 0 {
			t.Fatal("unlink advanced a blocked read")
		}
		first.Finish()
		first.Finish()
		synctest.Wait()
		if len(next) != 1 || !<-next {
			t.Fatal("queue did not recover")
		}
		head := queue.Reserve()
		if head.Wait(ctx) {
			t.Fatal("canceled head became active")
		}
		head.Finish()
		tail := queue.Reserve()
		defer tail.Finish()
		if !tail.Wait(context.Background()) {
			t.Fatal("empty queue did not restart")
		}
	})
}

func TestSourceInputOrderSurvivesReverseScheduling(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		var queue usbip.InputOrder
		var turns [128]*usbip.InputTurn
		for i := range turns {
			turns[i] = queue.Reserve()
		}
		done := make(chan int, len(turns))
		for i := len(turns) - 1; i >= 0; i-- {
			go func() {
				defer turns[i].Finish()
				ctx, cancel := context.WithCancel(context.Background())
				defer cancel()
				if i%5 == 0 {
					cancel()
				}
				if turns[i].Wait(ctx) {
					done <- i
				}
			}()
		}
		synctest.Wait()
		for i := range turns {
			if i%5 == 0 {
				continue
			}
			if len(done) == 0 || <-done != i {
				t.Fatalf("input %d out of order", i)
			}
		}
		if len(done) != 0 {
			t.Fatal("unlinked input appeared")
		}
	})
}
