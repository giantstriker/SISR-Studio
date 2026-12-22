//go:build studio

package gamepadupdated

import (
	"testing"

	"github.com/Alia5/SISR/input/viiperdevice"
	"github.com/Alia5/VIIPER/device/dualsense"
)

func TestPassthrough(t *testing.T) {
	for _, tt := range []struct {
		mode        viiperdevice.Type
		back, touch bool
	}{
		{viiperdevice.DeviceTypeDualSenseEdge, true, true},
		{viiperdevice.DeviceTypeDualSense, false, true},
		{viiperdevice.DeviceTypeDualShock4, false, true},
		{viiperdevice.DeviceTypeNS2Pro, true, false},
		{viiperdevice.DeviceTypeXbox360, false, false},
	} {
		for flags := range 4 {
			back, touch := flags&1 != 0, flags&2 != 0
			b, p := passthrough(tt.mode, back, touch)
			if b != (tt.back && back) || p != (tt.touch && touch) {
				t.Fatalf("unexpected passthrough %s %d", tt.mode, flags)
			}
		}
	}
}

func TestEdgePaddlesReport(t *testing.T) {
	pad, err := dualsense.NewEdge(nil)
	if err != nil {
		t.Fatal(err)
	}
	for _, tt := range []struct {
		button uint32
		mask   byte
	}{
		{dualsense.ButtonEdgeL4, 0x40}, {dualsense.ButtonEdgeR4, 0x80},
		{dualsense.ButtonEdgeLFn, 0x10}, {dualsense.ButtonEdgeRFn, 0x20},
		{0, 0},
	} {
		src := dualsense.NewInputState()
		src.Buttons = tt.button | dualsense.ButtonTouchpad | dualsense.ButtonCross
		wire, err := src.MarshalBinary()
		if err != nil {
			t.Fatal(err)
		}
		var decoded dualsense.InputState
		if err := decoded.UnmarshalBinary(wire); err != nil {
			t.Fatal(err)
		}
		pad.UpdateInputState(&decoded)
		report, ok := pad.HandleControl(0xa1, 1, 0x0101, 0, 64, nil)
		if !ok || len(report) != 64 || report[10] != tt.mask|2 || report[8] != 0x28 {
			t.Fatalf("unexpected Edge input report %x", report)
		}
	}
}
