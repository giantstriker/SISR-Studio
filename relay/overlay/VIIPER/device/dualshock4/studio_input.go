package dualshock4

import (
	"context"
	"errors"
	"slices"
	"time"

	"github.com/Alia5/VIIPER/device"
)

// MappedSourceSerial identifies Studio's private hardware-paced DS4 relay.
const MappedSourceSerial = "1111" + device.StudioRelaySerial

// Mutable report state is protected by DualShock4.mtx. A single pending
// notification is either buffered or reserved by an interrupt transfer.
type inputReports struct {
	inputCh      chan struct{}
	inputState   InputState
	pending      bool
	mappedSource bool
	nextReport   time.Time
	// A rapid press/release can reach the relay in one scheduler wakeup.
	// Save at most one digital edge. Analog samples still use latest state.
	changedAt, previousAt time.Time
	previous              InputState
	lastReport            time.Time
	idlePeriod            time.Duration
}

func (d *DualShock4) initInputReports() {
	d.inputState = *NewInputState()
	d.mappedSource = d.metaState.SerialNumber == MappedSourceSerial
	d.inputCh = make(chan struct{}, 1)
	d.pending = true
	d.inputCh <- struct{}{}
	if !d.mappedSource {
		return
	}

	// The default descriptor has shared slices. Only the relay may request
	// a 1 ms host poll. Keep OUT and the independent DS4 output unchanged.
	d.descriptor.Interfaces = slices.Clone(d.descriptor.Interfaces)
	for i := range d.descriptor.Interfaces {
		iface := &d.descriptor.Interfaces[i]
		iface.Endpoints = slices.Clone(iface.Endpoints)
		for j := range iface.Endpoints {
			ep := &iface.Endpoints[j]
			if ep.BEndpointAddress == EndpointIn {
				d.idlePeriod = time.Duration(ep.BInterval) * time.Millisecond
				ep.BInterval = 1
			}
		}
	}
}

// IdleReportInterval keeps the original keepalive rate while the relay is
// stationary. An arriving update wakes the transfer immediately.
func (d *DualShock4) IdleReportInterval(ep uint32) time.Duration {
	if ep == EndpointIn&0x7f {
		return d.idlePeriod
	}
	return 0
}

func (d *DualShock4) UpdateInputState(state *InputState) {
	if state == nil {
		return
	}
	d.mtx.Lock()
	hasGyro := state.GyroX != 0 || state.GyroY != 0 || state.GyroZ != 0
	unchanged := !hasGyro && *state == d.inputState && !d.lastReport.IsZero() && time.Since(d.lastReport) < 8*time.Millisecond
	if d.mappedSource && (state.Buttons != d.inputState.Buttons || state.DPad != d.inputState.DPad ||
		state.Touch1Active != d.inputState.Touch1Active || state.Touch2Active != d.inputState.Touch2Active) {
		if !d.changedAt.IsZero() {
			d.previousAt, d.previous = d.changedAt, d.inputState
		}
		d.changedAt = time.Now()
	}
	d.inputState = *state
	if !unchanged && !d.pending {
		d.pending = true
		d.inputCh <- struct{}{}
	}
	d.mtx.Unlock()
}

// Ordinary DS4 outputs retain their strict 1 ms interval. The source is
// already clocked by the incoming hardware. Allow two reports of jitter
// credit without accumulating credit across idle time. Late wakeups no
// longer move every subsequent 1 kHz report back by another timer tick.
func (d *DualShock4) trackReport(now time.Time) {
	d.lastReport = now
	if d.mappedSource {
		d.nextReport = d.nextReport.Add(time.Millisecond)
		if floor := now.Add(-time.Millisecond); d.nextReport.Before(floor) {
			d.nextReport = floor
		}
	} else {
		d.nextReport = now.Add(time.Millisecond)
	}
}

func (d *DualShock4) interruptInput(ctx context.Context) []byte {
	select {
	case <-ctx.Done():
		if !errors.Is(ctx.Err(), context.DeadlineExceeded) {
			return nil
		}
		d.mtx.Lock()
		// The USB/IP server can reuse its last report on an idle timeout.
		// Never expose a release ahead of its queued press.
		if !d.previousAt.IsZero() {
			d.mtx.Unlock()
			return nil
		}
		is, ms := d.inputState, *d.metaState
		d.mtx.Unlock()
		return d.buildUSBInputReport(&is, &ms)
	case <-d.inputCh:
	}
	d.mtx.Lock()
	if wait := time.Until(d.nextReport); wait > 0 && ctx.Err() == nil {
		d.mtx.Unlock()
		t := time.NewTimer(wait)
		select {
		case <-ctx.Done():
			t.Stop()
		case <-t.C:
		}
		d.mtx.Lock()
	}
	if ctx.Err() != nil {
		// An unlinked USB request may not consume the only pending change.
		// No other transfer or writer can have filled this one-slot channel.
		d.inputCh <- struct{}{}
		d.mtx.Unlock()
		return nil
	}
	now := time.Now()
	d.trackReport(now)
	is, ms := d.inputState, *d.metaState
	// Only replay a fresh edge if the newest state can follow immediately.
	// A stalled host or a sustained overload must never build a backlog.
	if !d.previousAt.IsZero() && now.Sub(d.previousAt) < time.Millisecond && !d.nextReport.After(now) {
		is = d.previous
		d.inputCh <- struct{}{}
	} else {
		d.pending = false
		d.changedAt = time.Time{}
	}
	d.previousAt = time.Time{}
	d.mtx.Unlock()
	return d.buildUSBInputReport(&is, &ms)
}
