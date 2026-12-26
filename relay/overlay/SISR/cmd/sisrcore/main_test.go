//go:build studio

package main

import (
	"context"
	"errors"
	"fmt"
	"sync"
	"sync/atomic"
	"testing"

	"github.com/Alia5/SISR/cli"
	"github.com/Alia5/SISR/input"
	"github.com/alecthomas/kong"
)

func TestStudioControllerOptions(t *testing.T) {
	for _, mode := range []string{"ns1pro", "ns2pro", "dualshock4", "xbox360", "dualsense", "dualsenseedge"} {
		var c cli.CLI
		parser, err := kong.New(&c, kong.Name("SISR"), kong.Exit(func(int) {}))
		if err != nil {
			t.Fatal(err)
		}
		_, err = parser.Parse([]string{"--default-controller-type=" + mode, "--back-button-passthrough=true", "--touchpad-passthrough=true"})
		if err != nil || c.SISR.DefaultControllerType != mode || !c.SISR.BackButtonPassthrough || !c.SISR.TouchpadPassthrough {
			t.Fatalf("Studio options did not reach SISR for %s: %v", mode, err)
		}
	}
}

func TestStopIsIdempotentWithoutHoldingSharedMutex(t *testing.T) {
	mu.Lock()
	savedSession, savedCancel := session, cancel
	defer func() {
		mu.Lock()
		session, cancel = savedSession, savedCancel
		mu.Unlock()
	}()
	var stop context.CancelFunc
	session, stop = context.WithCancel(context.Background())
	var calls atomic.Int32
	var observedLock atomic.Bool
	cancel = func() {
		if mu.TryLock() {
			mu.Unlock()
		} else {
			observedLock.Store(true)
		}
		calls.Add(1)
		stop()
	}
	mu.Unlock()
	SisrStop()
	var group sync.WaitGroup
	for range 24 {
		group.Go(SisrStop)
	}
	group.Wait()
	if calls.Load() != 1 || observedLock.Load() || session.Err() == nil {
		t.Fatalf("stop calls=%d, under shared mutex=%v", calls.Load(), observedLock.Load())
	}
}

func TestRelayReportsRealErrorsEvenDuringStop(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	for _, test := range []struct {
		err  error
		want int
	}{
		{nil, 0},
		{context.Canceled, 0},
		{fmt.Errorf("start: %w", context.Canceled), 0},
		{errors.Join(context.Canceled, context.Canceled), 0},
		{errors.New("relay failed"), 1},
		{errors.Join(context.Canceled, errors.New("relay failed")), 1},
		{input.ErrOutputRelease, 4},
		{errors.Join(context.Canceled, fmt.Errorf("stop: %w", input.ErrOutputRelease)), 4},
	} {
		if got := relayResult(ctx, test.err); got != test.want {
			t.Errorf("relayResult(%v) = %d, want %d", test.err, got, test.want)
		}
	}
	if got := relayResult(context.Background(), context.Canceled); got == 0 {
		t.Fatal("internal cancellation was reported as a host-requested stop")
	}
}
