package studiofeedback

import (
	"testing"
	"testing/synctest"
	"time"
)

func TestSafeExpiredFeedback(t *testing.T) {
	for _, tc := range []struct {
		name     string
		delayed  int
		age      time.Duration
		rebind   bool
		expected int
	}{
		{"fresh", 7, 299 * time.Millisecond, false, 7},
		{"limit", 7, maxAge, false, 7},
		{"stale_stop", 0, maxAge + time.Microsecond, false, 0},
		{"stale_power", 7, time.Second, false, 0},
		{"not_rumble", -1, time.Second, false, -1},
		{"rebound", 0, time.Second, true, -1},
	} {
		t.Run(tc.name, func(t *testing.T) {
			synctest.Test(t, func(t *testing.T) {
				var s Slot[int]
				gate := make(chan struct{})
				out := make(chan int, 8)
				s.Emit(10)
				off := s.BindWithExpiry(func(v int) {
					out <- v
					if v == 10 {
						<-gate
					}
				}, func(v int) (int, bool) { return 0, v >= 0 })
				if <-out != 10 {
					t.Fatal("first pulse")
				}
				s.Emit(tc.delayed)
				time.Sleep(tc.age)
				if tc.rebind {
					s.Bind(func(v int) { out <- v })
					off()
				}
				close(gate)
				synctest.Wait()
				if tc.expected >= 0 {
					select {
					case got := <-out:
						if got != tc.expected {
							t.Fatalf("got %d", got)
						}
					default:
						t.Fatal("missing follow-up")
					}
				}
				if len(out) != 0 {
					t.Fatal("sent a stale event")
				}
				s.Emit(11)
				if <-out != 11 {
					t.Fatal("new event failed")
				}
			})
		})
	}
}
func TestNoLateRegistrationStop(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		var s Slot[int]
		s.Emit(8)
		time.Sleep(maxAge + time.Millisecond)
		out := make(chan int, 4)
		s.BindWithExpiry(func(v int) { out <- v }, func(v int) (int, bool) { return 0, true })
		synctest.Wait()
		if len(out) != 0 {
			t.Fatal("pre-registration feedback escaped")
		}
		s.Emit(9)
		if <-out != 9 {
			t.Fatal("current input lost")
		}
	})
}
