//go:build studio

package viiperdevice

import (
	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
	"sync/atomic"
	"time"
)

type menuRequest struct {
	cursor uint64
	key    uint32
	at     time.Time
}
type menuPress struct {
	watch   atomic.Pointer[menuRequest]
	pending atomic.Pointer[menuRequest]
	active  uint32 // only SDL touches active and until
	until   time.Time
}

func (d *Device) RequestMenu(cursor uint64, key uint32) {
	watch := key&(1<<31) != 0
	key &^= 1 << 31
	if key == 0 || key >= 1<<15 || key&(key-1) != 0 || d.IsClosed() {
		return
	}
	if watch {
		d.menu.watch.Store(&menuRequest{cursor, key, time.Now()})
		return
	}
	d.menu.pending.Store(&menuRequest{cursor, key, time.Now()})
}
func (d *Device) MenuWork() bool { return d.menu.active != 0 || d.menu.pending.Load() != nil }

// Never replay a press already written by Steam, even if it was shorter
// than one UI frame. Unknown history and retired devices fail closed.
func (h *reportHistory) missing(q *menuRequest) bool {
	h.mu.Lock()
	defer h.mu.Unlock()
	if !h.mapped || h.generation.Load() != uint32(q.cursor>>32) {
		return false
	}
	distance := h.serial - uint32(q.cursor)
	if distance >= uint32(h.count) {
		return false
	}
	for n := uint32(0); n <= distance; n++ {
		if h.frames[(h.serial-1-n)%reportCount].keys&q.key != 0 {
			return false
		}
	}
	return true
}
func (d *Device) FlushMenu(valid bool) {
	m := &d.menu
	now := time.Now()
	old := m.active
	if !valid || !now.Before(m.until) {
		m.active = 0
	}
	if q := m.pending.Swap(nil); valid && q != nil && now.Sub(q.at) < 100*time.Millisecond && d.reports.missing(q) {
		m.active = q.key
		m.until = now.Add(64 * time.Millisecond)
	}
	if old != m.active {
		d.queueState(false)
	}
}

func (d *Device) marshalState() ([]byte, error) {
	data, err := d.marshalBase()
	// Stretch a native edge before the writer can coalesce it with release.
	if q := d.menu.watch.Load(); err == nil && q != nil {
		now := time.Now()
		if now.Sub(q.at) > 100*time.Millisecond || uint32(q.cursor>>32) != d.reports.generation.Load() {
			d.menu.watch.CompareAndSwap(q, nil)
		} else if p, ok := decodeReport(d.Type(), data); ok && p.keys&q.key != 0 && d.menu.watch.CompareAndSwap(q, nil) {
			d.menu.active = q.key
			d.menu.until = now.Add(64 * time.Millisecond)
		}
	}
	if err != nil || d.menu.active == 0 {
		return data, err
	}
	return withMenuKey(d.Type(), data, d.menu.active)
}
func withMenuKey(kind Type, data []byte, key uint32) ([]byte, error) {
	index := 0
	for index < 15 && key != 1<<index {
		index++
	}
	if index == 15 {
		return data, nil
	}
	sony := [15]uint32{dualsense.ButtonCross, dualsense.ButtonCircle, dualsense.ButtonSquare, dualsense.ButtonTriangle, dualsense.ButtonCreate, dualsense.ButtonPS, dualsense.ButtonOptions, dualsense.ButtonL3, dualsense.ButtonR3, dualsense.ButtonL1, dualsense.ButtonR1}
	pad := [15]uint8{11: dualsense.DPadUp, dualsense.DPadDown, dualsense.DPadLeft, dualsense.DPadRight}
	switch kind {
	case DeviceTypeXbox360:
		var s xbox360.InputState
		if err := s.UnmarshalBinary(data); err != nil {
			return nil, err
		}
		s.Buttons |= [15]uint32{xbox360.ButtonA, xbox360.ButtonB, xbox360.ButtonX, xbox360.ButtonY, xbox360.ButtonBack, xbox360.ButtonGuide, xbox360.ButtonStart, xbox360.ButtonLThumb, xbox360.ButtonRThumb, xbox360.ButtonLShoulder, xbox360.ButtonRShoulder, xbox360.ButtonDPadUp, xbox360.ButtonDPadDown, xbox360.ButtonDPadLeft, xbox360.ButtonDPadRight}[index]
		return s.MarshalBinary()
	case DeviceTypeDualShock4:
		var s dualshock4.InputState
		if err := s.UnmarshalBinary(data); err != nil {
			return nil, err
		}
		if index == 5 {
			s.Buttons |= dualshock4.ButtonPS
		} else {
			s.Buttons |= uint16(sony[index])
		}
		s.DPad |= pad[index]
		return s.MarshalBinary()
	case DeviceTypeDualSense, DeviceTypeDualSenseEdge:
		var s dualsense.InputState
		if err := s.UnmarshalBinary(data); err != nil {
			return nil, err
		}
		s.Buttons |= sony[index]
		s.DPad |= pad[index]
		return s.MarshalBinary()
	case DeviceTypeNS1Pro, DeviceTypeNS2Pro:
		var s ns2pro.InputState
		if err := s.UnmarshalBinary(data); err != nil {
			return nil, err
		}
		s.Buttons |= [15]uint32{ns2pro.ButtonB, ns2pro.ButtonA, ns2pro.ButtonY, ns2pro.ButtonX, ns2pro.ButtonMinus, ns2pro.ButtonHome, ns2pro.ButtonPlus, ns2pro.ButtonLeftStick, ns2pro.ButtonRightStick, ns2pro.ButtonL, ns2pro.ButtonR, ns2pro.ButtonUp, ns2pro.ButtonDown, ns2pro.ButtonLeft, ns2pro.ButtonRight}[index]
		return s.MarshalBinary()
	}
	return data, nil
}
