package dualsense

import "testing"

func TestStudioIdle(t *testing.T) {
	d := &DualSense{}
	for _, v := range []uint16{0, 0x0701, 0xff00} {
		if _, ok := d.HandleControl(33, 10, v, 0, 0, nil); !ok {
			t.Fatal(v)
		}
		b, ok := d.HandleControl(161, 2, 1, 0, 1, nil)
		if !ok || len(b) != 1 || b[0] != byte(v>>8) {
			t.Fatal(b)
		}
	}
	for _, a := range [][3]uint16{{2, 0, 0}, {0, 1, 0}, {0, 0, 1}} {
		if _, ok := d.HandleControl(33, 10, a[0], a[1], a[2], nil); ok {
			t.Fatal(a)
		}
	}
}
