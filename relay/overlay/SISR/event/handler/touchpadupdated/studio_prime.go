//go:build studio

package touchpadupdated

import (
	"context"
	"encoding"
	"github.com/Alia5/SISR/cmd"
	"github.com/Alia5/SISR/event/handler"
	"github.com/Alia5/SISR/sdl"

	"github.com/Alia5/SISR/input/viiperdevice"
)

// The upstream dual-pad release clears both slots. Resample only on
// dual-surface lifts so a resting finger on the other pad remains active.
func StudioTouchpadUp(c *cmd.SISRContext) handler.Operation[*sdl.GamepadTouchpadEvent] {
	prev := touchpadUp(c)
	return handler.Operation[*sdl.GamepadTouchpadEvent]{
		Event: sdl.EventTypeGamepadTouchpadUp,
		Handler: handler.HandleFunc(func(ctx context.Context, ev *sdl.GamepadTouchpadEvent) error {
			if err := prev(ctx, ev); err != nil {
				return err
			}
			c.Config.Lock()
			enabled := c.Config.TouchpadPassthrough
			c.Config.Unlock()
			if !enabled {
				return nil
			}
			id := sdl.GamepadID(ev.Which)
			dev, ok := c.DeviceStore.DeviceForID(id)
			if !ok {
				return nil
			}
			dev.Lock()
			defer dev.Unlock()
			gp := dev.RealGamepad
			if gp != nil && gp.ID() == id && gp.NumTouchpads() > 1 && dev.ViiperDevice != nil && dev.CheckOutputSource() {
				v := dev.ViiperDevice
				switch v.Type() {
				case viiperdevice.DeviceTypeDualShock4, viiperdevice.DeviceTypeDualSense, viiperdevice.DeviceTypeDualSenseEdge:
					PrimeContacts(gp, v.Type(), v.State())
					v.QueueStateSend()
				}
			}
			return nil
		}),
	}
}

type contactReader interface {
	NumTouchpads() int
	NumTouchpadFingers(int) int
	GetTouchpadFinger(int, int) (bool, bool, float32, float32, float32)
}

// PrimeContacts restores stationary touches into the newly neutralized output.
// Use exactly the same coordinates and two-contact slots as live SDL events.
// Called by the single SDL producer with the authorized device locked.
func PrimeContacts(gp contactReader, kind viiperdevice.Type, state *encoding.BinaryMarshaler) {
	var update = updateTouchpadStateDS4
	switch kind {
	case viiperdevice.DeviceTypeDualShock4:
	case viiperdevice.DeviceTypeDualSense, viiperdevice.DeviceTypeDualSenseEdge:
		update = updateTouchpadStateDualSense
	default:
		return
	}
	pads := min(gp.NumTouchpads(), 2)
	if pads == 2 && *state != nil {
		// Reset contact flags only. The rest of this report contains live
		// gamepad state and must survive reconstruction of the contacts.
		for finger := int32(0); finger < 2; finger++ {
			update(0, finger, 0, 0, false, false, false, state)
		}
	}
	count := 0
	for pad := 0; pad < pads; pad++ {
		fingers := min(gp.NumTouchpadFingers(pad), 2)
		for finger := 0; finger < fingers; finger++ {
			ok, down, x, y, _ := gp.GetTouchpadFinger(pad, finger)
			if !ok || !down || !(x >= 0 && x <= 1 && y >= 0 && y <= 1) {
				continue
			}
			if pads == 2 {
				x = (x + float32(pad)) * 0.5
			}
			update(int32(pad), int32(finger), x, y, true, true, pads == 2, state)
			count++
			if count == 2 {
				return
			}
		}
	}
}
