package gamepadupdated

import (
	"context"
	"log/slog"

	"github.com/Alia5/SISR/cmd"
	"github.com/Alia5/SISR/event/handler"
	"github.com/Alia5/SISR/event/handler/touchpadupdated"
	"github.com/Alia5/SISR/input"
	"github.com/Alia5/SISR/input/viiperdevice"
	"github.com/Alia5/SISR/sdl"
)

func GamepadUpdated(c *cmd.SISRContext) handler.Operation[*sdl.GamepadDeviceEvent] {
	return handler.Operation[*sdl.GamepadDeviceEvent]{
		Event:   sdl.EventTypeGamepadUpdateComplete,
		Handler: handler.HandleFunc(gpUpdate(c)),
	}
}

func gpUpdate(c *cmd.SISRContext) func(ctx context.Context, ev *sdl.GamepadDeviceEvent) error {
	return func(ctx context.Context, ev *sdl.GamepadDeviceEvent) error {
		gpID := sdl.GamepadID(ev.Which)
		dev, ok := c.DeviceStore.DeviceForID(gpID)
		if !ok {
			return nil
		}
		dev.Lock()
		defer dev.Unlock()

		if !dev.CheckOutputSource() {
			return nil
		}

		// Steam can expose a distinct mapped slot, or put its mapping on
		// the verified HID itself. In both cases a paddle-only input must
		// reach the output without waiting for a mapped button transition.
		physical := dev.RealGamepad.ID() == gpID
		mapped := dev.SteamVirtualGamepad.ID() == gpID
		back, touch := false, false
		// The mapped converter rebuilds the button mask on every update.
		// Restore held physical paddles and the touch click on those frames too.
		if (physical || mapped) && dev.ViiperDevice != nil {
			c.Config.Lock()
			back, touch = passthrough(dev.ViiperDevice.Type(), c.Config.BackButtonPassthrough, c.Config.TouchpadPassthrough)
			c.Config.Unlock()
		}
		if !mapped && !back && !touch {
			return nil
		}

		if dev.ViiperDevice == nil {
			if c.SingleOutput {
				return nil
			}
			slog.Debug("No VIIPER device for gamepad found, scheduling create", "id", gpID)
			handler.CreateViiperDevice(ctx, c, gpID, dev)
			return nil
		}
		if dev.ViiperDevice.IsClosed() {
			slog.Info("VIIPER device is closed, cleaning up...", "id", gpID)
			// clear, exit, is recreated on next event
			dev.DetachOutput()
			return nil
		}
		sendState(dev, back, touch)
		return nil
	}
}

// PrimeOutput runs exactly once for a newly authorized pair, on the SDL event
// thread with the device already locked. A held button need not generate an
// event between attaching a new USB model and the user's eventual release.
func PrimeOutput(c *cmd.SISRContext, dev *input.Device) bool {
	if dev == nil || dev.ViiperDevice == nil || dev.ViiperDevice.IsClosed() || !dev.CheckOutputSource() {
		return false
	}
	c.Config.Lock()
	back, touch := passthrough(dev.ViiperDevice.Type(), c.Config.BackButtonPassthrough, c.Config.TouchpadPassthrough)
	c.Config.Unlock()
	dev.ViiperDevice.EnableBridgePaddles(back && dev.BridgeSource())
	if touch {
		touchpadupdated.PrimeContacts(dev.RealGamepad, dev.ViiperDevice.Type(), dev.ViiperDevice.State())
	}
	sendState(dev, back, touch)
	return true
}

func sendState(dev *input.Device, back, touch bool) {
	dType := dev.ViiperDevice.Type()

	switch dType {
	case viiperdevice.DeviceTypeXbox360:
		toXbox360State(dev.SteamVirtualGamepad, dev.ViiperDevice.State())
	case viiperdevice.DeviceTypeDualShock4:
		toDualShock4State(dev.SteamVirtualGamepad, dev.ViiperDevice.State())
		if touch {
			ds4TouchpadClickPassthrough(dev.RealGamepad, dev.ViiperDevice.State())
		}
	case viiperdevice.DeviceTypeDualSense, viiperdevice.DeviceTypeDualSenseEdge:
		toDualSenseState(dev.SteamVirtualGamepad, dev.ViiperDevice.State())
		if back {
			dualSenseBackButtonPassthrough(dev.RealGamepad, dev.ViiperDevice.State())
		}
		if touch {
			dualSenseTouchpadClickPassthrough(dev.RealGamepad, dev.ViiperDevice.State())
		}
	case viiperdevice.DeviceTypeNS1Pro, viiperdevice.DeviceTypeNS2Pro:
		toNS2ProState(dev.SteamVirtualGamepad, dev.ViiperDevice.State())
		if back {
			ns2ProBackButtonPassthrough(dev.RealGamepad, dev.ViiperDevice.State())
		}
	default:
		slog.Warn("Cant update unknown VIIPER device type", "device_type", dType)
	}
	dev.ViiperDevice.QueueStateSend()
}

func passthrough(kind viiperdevice.Type, back, touch bool) (bool, bool) {
	switch kind {
	case viiperdevice.DeviceTypeDualSenseEdge:
		return back, touch
	case viiperdevice.DeviceTypeDualSense, viiperdevice.DeviceTypeDualShock4:
		return false, touch
	case viiperdevice.DeviceTypeNS1Pro, viiperdevice.DeviceTypeNS2Pro:
		return back, false
	default:
		return false, false
	}
}
