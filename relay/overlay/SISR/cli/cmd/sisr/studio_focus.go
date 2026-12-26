//go:build studio

package sisr

import (
	"context"
	"log/slog"
	"time"

	"github.com/Alia5/SISR/cmd"
)

// Only reassert Studio's own layout. A short Steam slot replacement or
// unplugged controller must not repeatedly launch steam:// requests.
type layoutRecovery struct {
	first, missing, next time.Time
	started              bool
	backoff              time.Duration
	done                 chan struct{}
}

func (f *layoutRecovery) due(now time.Time, missingMapping bool) bool {
	if !f.started {
		if f.first.IsZero() {
			f.first = now.Add(2 * time.Second)
		}
		if now.Before(f.first) {
			return false
		}
		f.started = true
		f.next = now.Add(2 * time.Second)
		return true
	}
	if !missingMapping {
		f.missing = time.Time{}
		f.backoff = 0
		return false
	}
	if f.missing.IsZero() {
		f.missing = now
	}
	if now.Sub(f.missing) < 750*time.Millisecond || now.Before(f.next) {
		return false
	}
	f.backoff = min(30*time.Second, max(5*time.Second, f.backoff*2))
	f.next = now.Add(f.backoff)
	return true
}

func (f *layoutRecovery) poll(ctx context.Context, c *cmd.SISRContext, missing bool, now time.Time) {
	if c.BindingEnforcer == nil || c.Config.AllowSteamDesktopLayout || ctx.Err() != nil {
		return
	}
	if f.done != nil {
		select {
		case <-f.done:
			f.done = nil
		default:
			return
		}
	}
	if !f.due(now, missing) {
		return
	}
	done := make(chan struct{})
	f.done = done
	go func() {
		defer close(done)
		if ctx.Err() == nil {
			if err := c.BindingEnforcer.ForceOwnAppID(); err != nil {
				slog.Warn("Could not apply Studio Steam Input layout", "error", err)
			}
		}
	}()
}

// Complete any in-flight request before shutdown releases forced input.
func (f *layoutRecovery) wait() {
	if f.done != nil {
		<-f.done
	}
}
