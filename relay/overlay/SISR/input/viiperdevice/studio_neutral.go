//go:build studio

package viiperdevice

import (
	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
)

// Neutralize is called by the single SDL producer after detaching its
// feedback consumer. Discard queued button/axis updates and start a fresh
// typed state, including the model's rest position and inactive contacts.
func (d *Device) Neutralize() {
	d.SetOutputMapped(false)
	d.rumble.Store(0)
	d.effects.Store(nil)
	if d.IsClosed() {
		return
	}
	switch d.Type() {
	case DeviceTypeDualSense, DeviceTypeDualSenseEdge:
		d.state = dualsense.NewInputState()
	case DeviceTypeDualShock4:
		d.state = dualshock4.NewInputState()
	case DeviceTypeNS1Pro, DeviceTypeNS2Pro:
		d.state = ns2pro.NewInputState()
	case DeviceTypeXbox360:
		d.state = xbox360.NewInputState()
	default:
		return
	}
	for {
		select {
		case <-d.stateChan:
		default:
			d.queueState(true)
			return
		}
	}
}
