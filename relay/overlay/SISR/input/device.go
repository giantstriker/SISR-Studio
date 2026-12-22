package input

import (
	"log/slog"
	"sync"

	"github.com/Alia5/SISR/input/viiperdevice"
	"github.com/Alia5/SISR/sdl"
	"github.com/Alia5/VIIPER/device/dualshock4"
)

type Device struct {
	RealGamepad         *sdl.Gamepad
	SteamVirtualGamepad *sdl.Gamepad
	ViiperDevice        *viiperdevice.Device

	source sourceBinding
	mtx    sync.Mutex
}

func (d *Device) Lock() {
	d.mtx.Lock()
}

func (d *Device) Unlock() {
	d.mtx.Unlock()
}

func (d *Device) Gamepad(id sdl.GamepadID) (gp *sdl.Gamepad, isVirtual bool, err error) {
	if d.RealGamepad != nil && d.RealGamepad.ID() == id {
		return d.RealGamepad, false, nil
	}
	if d.SteamVirtualGamepad != nil && d.SteamVirtualGamepad.ID() == id {
		return d.SteamVirtualGamepad, true, nil
	}
	return gp, isVirtual, ErrNoDeviceForID
}

func (d *Device) Close() {
	// A verified HID endpoint can itself provide the Steam handle.
	if d.RealGamepad == d.SteamVirtualGamepad {
		d.SteamVirtualGamepad = nil
	}
	if d.RealGamepad != nil {
		slog.Debug("Closing real gamepad", "id", d.RealGamepad.ID())
		d.RealGamepad.Close()
		d.RealGamepad = nil
	}
	if d.SteamVirtualGamepad != nil {
		slog.Debug("Closing steam virtual gamepad", "id", d.SteamVirtualGamepad.ID())
		d.SteamVirtualGamepad.Close()
		d.SteamVirtualGamepad = nil
	}
	if d.ViiperDevice != nil {
		slog.Debug("Closing VIIPER device", "info", d.ViiperDevice.Info())
		err := d.ViiperDevice.Close()
		if err != nil {
			slog.Error("Failed to close VIIPER device", "error", err)
		}
		d.ViiperDevice = nil
	}
}

func (d *Device) SetViiperDevice(vd *viiperdevice.Device) {
	if d.ViiperDevice != nil {
		slog.Warn("Device already has a VIIPER device assigned, Overwriting")
		err := d.ViiperDevice.Close()
		if err != nil {
			slog.Error("Failed to close existing VIIPER device when setting new one", "error", err)
		}
	}
	d.ViiperDevice = vd
	go d.handleFeedback(vd)
}

func (d *Device) handleFeedback(vd *viiperdevice.Device) {
	// Release a blocked writer if the feedback decoder exits unexpectedly.
	defer vd.Close()
	for {
		select {
		case fb := <-vd.FeedbackCh:
			if fb == nil {
				slog.Warn("Received nil feedback for VIIPER device; stopping feedback handling")
				return
			}
			// The Rust host owns motor output. Sending the same feedback to the
			// Steam slot as well can double effects or keep a motor running.
			vd.CaptureRumble(fb)
			if ps, ok := fb.(*dualshock4.OutputState); ok && ps != nil && ps.UpdateFlags&dualshock4.UpdateFlagLED != 0 {
				d.handleLightbar(vd, ps)
			}
		case e := <-vd.FeedbackErrCh:
			if e != nil {
				slog.Debug("feedback error", "error", e)
			}
			return
		case <-vd.DeviceCtx.Done():
			slog.Debug("VIIPER device context done, stopping feedback handling")
			return
		}
	}
}

func (d *Device) handleLightbar(vd *viiperdevice.Device, os *dualshock4.OutputState) {
	d.mtx.Lock()
	defer d.mtx.Unlock()
	gp := d.SteamVirtualGamepad
	if gp == nil || vd != d.ViiperDevice || vd.IsClosed() {
		return
	}

	// TODO: handleFlashOnFlashOff
	rgp := d.RealGamepad
	if rgp != nil {
		props := rgp.GetProperties()
		switch {
		case props == 0:
		case sdl.GetBooleanProperty(props, sdl.PropGamepadCapRGBLEDBoolean(), false):
			_ = gp.SetLED(os.LedRed, os.LedGreen, os.LedBlue)
		case sdl.GetBooleanProperty(props, sdl.PropGamepadCapMonoLEDBoolean(), false):
			avg := (os.LedRed + os.LedGreen + os.LedBlue)
			_ = gp.SetLED(avg, avg, avg)
		}
	}
}
