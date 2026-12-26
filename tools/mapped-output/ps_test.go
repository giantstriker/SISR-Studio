package main

import "testing"

func TestPSMappedState(t *testing.T) {
	p := psFrame(state{Buttons: 0xf319, LT: 30, RT: 29, LX: -32768, LY: 32767, RX: 32767, RY: -32768})
	if p.Buttons != 0x27f0 || p.DPad != 9 || p.L2 != 30 || p.R2 != 29 || p.LX != -128 || p.LY != -128 || p.RX != 127 || p.RY != 127 {
		t.Fatalf("unexpected mapped PS state: %+v", p)
	}
	n := psFrame(state{})
	if n.Buttons != 0 || n.DPad != 0 || n.LY != 0 || n.RY != 0 {
		t.Fatal("neutral state changed")
	}
	if !validModel(imported{VID: 0x054c, PID: 0x09cc}, "dualshock4") || validModel(imported{VID: 0x045e, PID: 0x028e}, "dualshock4") {
		t.Fatal("wrong PS binding")
	}
}
