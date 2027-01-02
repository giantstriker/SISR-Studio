//go:build studio

package viiperdevice

import (
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/viiperclient"
	"testing"
	"time"
)

func TestMenuPulse(t *testing.T) {
	d := testPad(t)
	d.deviceInfo = &viiperclient.Device{Type: string(DeviceTypeXbox360)}
	d.state = xbox360.NewInputState()
	d.stateChan = make(chan queuedState, 4)
	d.SetOutputMapped(true)
	gen := d.reports.generation.Load()
	d.reports.publish(gen, padReport{model: 1})
	cursor := uint64(gen)<<32 | 1
	d.RequestMenu(cursor, 1<<11)
	d.FlushMenu(true)
	if d.menu.active != 1<<11 {
		t.Fatal("missing press")
	}
	p, _ := decodeReport(d.Type(), (<-d.stateChan).data)
	if p.keys != 1<<11 {
		t.Fatal(p)
	}
	d.menu.until = time.Time{}
	d.FlushMenu(true)
	p, _ = decodeReport(d.Type(), (<-d.stateChan).data)
	if p.keys != 0 {
		t.Fatal("stuck")
	}
	d.reports.publish(gen, padReport{model: 1, keys: 1})
	d.reports.publish(gen, padReport{model: 1})
	d.RequestMenu(cursor, 1)
	d.FlushMenu(true)
	if len(d.stateChan) != 0 {
		t.Fatal("duplicate")
	}
	d.RequestMenu(cursor, 2)
	d.SetOutputMapped(false)
	d.FlushMenu(true)
	if len(d.stateChan) != 0 {
		t.Fatal("stale")
	}
}
func TestMenuModels(t *testing.T) {
	for _, kind := range []Type{DeviceTypeXbox360, DeviceTypeDualShock4, DeviceTypeDualSense, DeviceTypeDualSenseEdge, DeviceTypeNS1Pro, DeviceTypeNS2Pro} {
		d := testPad(t)
		d.deviceInfo = &viiperclient.Device{Type: string(kind)}
		d.stateChan = make(chan queuedState, 2)
		d.RefreshNeutralInput()
		base, err := d.marshalBase()
		if err != nil {
			t.Fatal(err)
		}
		for i := 0; i < 15; i++ {
			key := uint32(1) << i
			data, err := withMenuKey(kind, base, key)
			p, ok := decodeReport(kind, data)
			if err != nil || !ok || p.keys != key {
				t.Fatalf("%s bit %d: %x %v", kind, i, p.keys, err)
			}
		}
	}
}
