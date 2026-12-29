//go:build studio

package input

import (
	"sync/atomic"

	"github.com/Alia5/SISR/input/viiperdevice"
)

// A Studio session owns one USB controller. The real/Steam pair only
// borrows it while authorized. The feedback reader outlives SDL slot changes.
type StudioOutput struct {
	Pad   *viiperdevice.Device
	route atomic.Pointer[Device]
}

func NewStudioOutput(v *viiperdevice.Device) *StudioOutput {
	out := &StudioOutput{Pad: v}
	v.Neutralize()
	go readFeedback(v, out.route.Load, true)
	return out
}

// On the SDL thread with d locked. Never transfer input authority from an
// asynchronous create result. Only the currently verified pair may borrow.
func (out *StudioOutput) Bind(d *Device) bool {
	if d == nil || !d.source.active || d.RealGamepad == nil || d.SteamVirtualGamepad == nil || out.Pad.IsClosed() {
		return false
	}
	if out.route.Load() == d {
		return d.ViiperDevice == out.Pad
	}
	if out.route.Load() != nil || d.ViiperDevice != nil {
		return false
	}
	out.Pad.SetOutputMapped(true)
	d.borrowed = out
	d.ViiperDevice = out.Pad
	out.route.Store(d)
	return true
}

// Called by the SDL thread after CheckOutputSource. Only the verified
// intermediate controller may contribute the four out-of-band paddle bits.
func (d *Device) BridgeSource() bool {
	return d.source.active && d.borrowed != nil && (d.source.gihSource || d.source.xboxRelay || isGihSourceSerial(d.source.path))
}

// Caller holds d's lock. Unlink first, then replace all pending input with
// neutral. Even a last SDL removal followed by d.Close cannot close the pad.
func (d *Device) DetachOutput() {
	d.detachOutput()
}

func (d *Device) detachOutput() {
	if out := d.borrowed; out != nil {
		d.borrowed = nil
		d.ViiperDevice = nil
		if out.route.CompareAndSwap(d, nil) {
			out.Pad.Neutralize()
		}
	} else if d.ViiperDevice != nil {
		_ = d.ViiperDevice.Close()
		d.ViiperDevice = nil
	}
}

func (out *StudioOutput) Close() {
	if d := out.route.Load(); d != nil {
		d.Lock()
		if d.borrowed == out {
			d.detachOutput()
		}
		d.Unlock()
	}
	_ = out.Pad.Close()
}
