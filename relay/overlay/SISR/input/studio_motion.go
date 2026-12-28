//go:build studio

package input

import (
	"time"

	"github.com/Alia5/SISR/input/viiperdevice"
)

// MotionOnly lives on the SDL event thread. A keyboard/mouse layout may never
// create a Steam XInput slot. Let the one verified source supply sensors to
// the existing USB controller without lending it any gamepad input authority.
// In particular never set Device.ViiperDevice, bind feedback or mark it mapped.
type MotionOnly struct {
	source *Device
	pad    *viiperdevice.Device
	last   time.Time
}

func acceptsMotion(pad *viiperdevice.Device) bool {
	if pad == nil || pad.IsClosed() {
		return false
	}
	switch pad.Type() {
	case viiperdevice.DeviceTypeDualShock4, viiperdevice.DeviceTypeDualSense,
		viiperdevice.DeviceTypeDualSenseEdge, viiperdevice.DeviceTypeNS1Pro, viiperdevice.DeviceTypeNS2Pro:
		return true
	default:
		return false
	}
}

// Called by the single-output poll after PhysicalOnline and before Bind.
// Do not keep a motion sample across unplug, replacement or Steam acquisition.
// Report a fresh neutral write so the caller can defer the next keepalive.
func (m *MotionOnly) Select(physical *Device, pad *viiperdevice.Device, enabled bool, count int) bool {
	if !enabled || count != 1 || physical == nil || !acceptsMotion(pad) {
		physical, pad = nil, nil
	}
	if m.source == physical && m.pad == pad {
		return false
	}
	previous := m.pad
	*m = MotionOnly{source: physical, pad: pad}
	if previous != nil && previous != pad && !previous.IsClosed() {
		previous.RefreshNeutralInput()
	}
	if pad != nil {
		// Start from a new neutral state even if the previous controller
		// was mapped. The USB feedback sequence is independent of this.
		pad.RefreshNeutralInput()
	}
	return pad != nil
}

// Caller holds source's lock and has matched the real SDL instance ID.
func (m *MotionOnly) Target(source *Device) *viiperdevice.Device {
	if m.source != source || source == nil || source.RealGamepad == nil ||
		source.SteamVirtualGamepad != nil || source.ViiperDevice != nil ||
		source.borrowed != nil || m.pad == nil || m.pad.IsClosed() {
		return nil
	}
	return m.pad
}

func (m *MotionOnly) Published(now time.Time) { m.last = now }

// Maintain neutral controls, but never insert a synthetic gravity sample
// every 200 ms in a live motion stream. Expire a silent source separately.
func (m *MotionOnly) Fresh(now time.Time) bool {
	return m.pad != nil && !m.last.IsZero() && now.Sub(m.last) < 150*time.Millisecond
}
