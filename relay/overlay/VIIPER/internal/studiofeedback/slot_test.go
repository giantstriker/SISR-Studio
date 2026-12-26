package studiofeedback

import (
	"testing"
	"time"
)

func TestRegistrationDoesNotBlockInputOrReplayOldRumble(t *testing.T) {
	var slot Slot[int]
	slot.Emit(100)
	output := make(chan int)
	defer func() { slot.Bind(nil) }()
	registered := make(chan struct{})
	go func() { slot.Bind(func(v int) { output <- v }); close(registered) }()
	select {
	case <-registered:
	case <-time.After(time.Second):
		t.Fatal("stream registration blocked on first output")
	}
	select {
	case v := <-output:
		if v != 100 {
			t.Fatal(v)
		}
	case <-time.After(time.Second):
		t.Fatal("missing first report")
	}
}

func TestStopWinsWhileInitialCallbackStalls(t *testing.T) {
	var s Slot[int]
	s.Emit(1)
	entered, unblock := make(chan struct{}), make(chan struct{})
	next := make(chan int, 1)
	s.Bind(func(v int) {
		if v == 1 {
			close(entered)
			<-unblock
			return
		}
		next <- v
	})
	select {
	case <-entered:
	case <-time.After(time.Second):
		t.Fatal("initial report not delivered")
	}
	for i := 2; i < 100; i++ {
		s.Emit(i)
	}
	s.Emit(0)
	close(unblock)
	select {
	case v := <-next:
		if v != 0 {
			t.Fatalf("stale vibration %d instead of stop", v)
		}
	case <-time.After(time.Second):
		t.Fatal("stop lost")
	}
}

func TestExpiredAndUnregisteredReportsCannotReachLaterCallbacks(t *testing.T) {
	var s Slot[int]
	s.Emit(8)
	s.at = time.Now().Add(-2 * maxAge)
	got := make(chan int, 4)
	off := s.Bind(func(v int) { got <- v })
	// Wait for the short initial flush to finish with a bounded wait.
	deadline := time.Now().Add(time.Second)
	for {
		s.mu.Lock()
		done := !s.flushing
		s.mu.Unlock()
		if done {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("initial flush still busy")
		}
		time.Sleep(time.Millisecond)
	}
	off()
	s.Emit(9)
	s.Bind(func(v int) { got <- v })
	off() // cleanup of an old stream must not clear a newer binding
	s.Emit(10)
	select {
	case v := <-got:
		if v != 10 {
			t.Fatalf("unexpected stale report %d", v)
		}
	default:
		t.Fatal("current callback cleared by previous stream")
	}
}
