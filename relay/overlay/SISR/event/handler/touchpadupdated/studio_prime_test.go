//go:build studio

package touchpadupdated

import (
	"encoding"
	"math"
	"testing"

	"github.com/Alia5/SISR/input/viiperdevice"
	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
)

type touchProbe struct {
	pads, fingers int
	read          func(p, f int) (bool, bool, float32, float32, float32)
}

func (p touchProbe) NumTouchpads() int          { return p.pads }
func (p touchProbe) NumTouchpadFingers(int) int { return p.fingers }
func (p touchProbe) GetTouchpadFinger(pad, finger int) (bool, bool, float32, float32, float32) {
	return p.read(pad, finger)
}

func TestPrimeStationaryContacts(t *testing.T) {
	var state encoding.BinaryMarshaler
	dual := touchProbe{2, 1, func(p, f int) (bool, bool, float32, float32, float32) {
		return true, true, 0.5, 0.5, 0
	}}
	PrimeContacts(dual, viiperdevice.DeviceTypeDualShock4, &state)
	ps4 := state.(*dualshock4.InputState)
	if !ps4.Touch1Active || !ps4.Touch2Active || ps4.Touch1X != dualshock4.TouchpadMaxX/4 || ps4.Touch2X != dualshock4.TouchpadMaxX*3/4 {
		t.Fatalf("contacts: %+v", ps4)
	}
	dual.read = func(p, f int) (bool, bool, float32, float32, float32) { return true, p == 0, 0.5, 0.5, 0 }
	PrimeContacts(dual, viiperdevice.DeviceTypeDualShock4, &state)
	if !ps4.Touch1Active || ps4.Touch2Active || ps4.Touch1X != dualshock4.TouchpadMaxX/4 {
		t.Fatal("remaining left contact lost")
	}
	for _, kind := range []viiperdevice.Type{viiperdevice.DeviceTypeDualSense, viiperdevice.DeviceTypeDualSenseEdge} {
		state = nil
		onlySecond := touchProbe{1, 2, func(p, f int) (bool, bool, float32, float32, float32) {
			return true, f == 1, 0.5, 1, 1
		}}
		PrimeContacts(onlySecond, kind, &state)
		ps5 := state.(*dualsense.InputState)
		if ps5.Touch1Active || !ps5.Touch2Active || ps5.Touch2Y != dualsense.TouchpadMaxY {
			t.Fatalf("contacts: %+v", ps5)
		}
	}
	state = nil
	invalid := touchProbe{500, 500, func(p, f int) (bool, bool, float32, float32, float32) {
		if p >= 2 || f >= 2 {
			t.Fatal("unbounded contact")
		}
		return true, true, float32(math.NaN()), -1, 1
	}}
	PrimeContacts(invalid, viiperdevice.DeviceTypeDualSense, &state)
	PrimeContacts(dual, viiperdevice.DeviceTypeXbox360, &state)
	if state != nil {
		t.Fatal("invented contact")
	}
}
