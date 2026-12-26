//go:build studio

package sisr

import (
	"context"
	"log/slog"
	"time"

	"github.com/Alia5/SISR/input"
	"github.com/Alia5/SISR/sdl"
)

// A stable scheduling key, never an SDL source. Only one create is in
// flight. Even a late result must match the currently selected model.
const studioSlot sdl.GamepadID = 0

// Give Windows and polling consumers a distinct disconnected interval.
// Only a change of output model uses this delay, never the physical source.
const modelDisconnectInterval = 800 * time.Millisecond

// Steam can assign the old XInput slot to the neutral virtual pad while
// the physical gamepad is unplugged. Only a real removal (old endpoint
// closed + empty store) arms one release. A game launch alone never does.
type slotRecovery struct {
	previous, returned *input.Device
	unplugged          bool
	mode               string
	since, resume      time.Time
}

// On the SDL thread. Return true only while deliberately leaving USB free.
func (o *outputSession) recoverSlot(mode string, now time.Time, mapped, empty bool, physical *input.Device) bool {
	r := &o.replug
	if mapped {
		*r = slotRecovery{previous: o.owner, mode: mode}
		return false
	}
	if r.mode != mode {
		*r = slotRecovery{}
		return false
	}
	if !r.resume.IsZero() {
		return now.Before(r.resume)
	}
	if r.previous == nil {
		return false
	}
	if empty && r.previous.RealGamepad == nil {
		r.unplugged = true
	}
	if !r.unplugged {
		return false
	}
	if physical == nil || physical != r.returned || o.output == nil || o.usbModel() != mode {
		r.returned = physical
		r.since = now
		return false
	}
	if now.Sub(r.since) < 2*time.Second {
		return false
	}
	slog.Info("Releasing neutral USB controller once after physical reconnect", "mode", mode)
	o.output.Close()
	o.output = nil
	o.retry = time.Time{}
	*r = slotRecovery{mode: mode, resume: now.Add(1500 * time.Millisecond)}
	return true
}

func (o *outputSession) maintain(ctx context.Context, bridge input.ViiperBridge, mode string, now time.Time) {
	if !o.armed || ctx.Err() != nil || bridge == nil {
		return
	}
	if o.output != nil {
		if !o.output.Pad.IsClosed() && o.output.Pad.Info().Type == mode {
			return
		}
		old := o.output.Pad.Info().Type
		o.output.Close()
		o.output = nil
		delay := 40 * time.Millisecond
		if old != mode {
			delay = modelDisconnectInterval
			slog.Info("Retired USB output before model change", "previous", old, "next", mode, "disconnect", delay)
		}
		o.retry = now.Add(delay)
		return
	}
	if o.cancel != nil {
		if o.creating != mode {
			// Abort the superseded create, but still consume and close a
			// delayed result before trying another physical USB attachment.
			o.cancel()
		}
		select {
		case pad := <-o.attached:
			if pad != nil && !pad.IsClosed() && pad.Info().Type == mode && ctx.Err() == nil {
				o.output = input.NewStudioOutput(pad)
				o.idleAt = now.Add(200 * time.Millisecond)
				slog.Info("Studio USB controller connected", "mode", mode)
			} else if pad != nil {
				_ = pad.Close()
				o.retry = now.Add(modelDisconnectInterval)
			}
		case err := <-o.failed:
			slog.Warn("Studio USB controller unavailable; retrying", "mode", mode, "error", err)
		default:
			return
		}
		o.cancel()
		o.attached, o.failed, o.cancel, o.creating = nil, nil, nil, ""
		if o.retry.Before(now.Add(120 * time.Millisecond)) {
			o.retry = now.Add(120 * time.Millisecond)
		}
		return
	}
	if now.Before(o.retry) || !bridge.Ready() || bridge.IsCreateDeviceScheduled(studioSlot) {
		return
	}
	create, cancel := context.WithTimeout(ctx, 5*time.Second)
	o.cancel, o.creating = cancel, mode
	o.attached, o.failed = bridge.CreateDevice(create, studioSlot, mode)
}

func (o *outputSession) close() {
	outputActive.Store(false)
	feedbackOwner.Store(nil)
	outputStage.Store(0)
	if o.pending != nil {
		o.pending.result <- -4
		o.pending = nil
	}
	if o.cancel != nil {
		o.cancel()
		select {
		case pad := <-o.attached:
			if pad != nil {
				_ = pad.Close()
			}
		default:
		}
		o.attached, o.failed, o.cancel, o.creating = nil, nil, nil, ""
	}
	if o.output != nil {
		o.output.Close()
		o.output = nil
	}
	o.focus.wait()
}
