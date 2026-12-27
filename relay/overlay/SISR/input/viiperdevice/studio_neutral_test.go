//go:build studio

package viiperdevice

import (
	"bytes"
	"encoding"
	"testing"

	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/viiperclient"
)

func TestNeutralOverwritesPendingInputAndEffects(t *testing.T) {
	for mode, neutral := range map[Type]encoding.BinaryMarshaler{
		DeviceTypeXbox360:       xbox360.NewInputState(),
		DeviceTypeDualShock4:    dualshock4.NewInputState(),
		DeviceTypeNS1Pro:        ns2pro.NewInputState(),
		DeviceTypeNS2Pro:        ns2pro.NewInputState(),
		DeviceTypeDualSense:     dualsense.NewInputState(),
		DeviceTypeDualSenseEdge: dualsense.NewInputState(),
	} {
		t.Run(string(mode), func(t *testing.T) {
			d := testPad(t)
			d.deviceInfo = &viiperclient.Device{Type: string(mode)}
			d.stateChan = make(chan queuedState, 2)
			d.stateChan <- queuedState{data: []byte{0xff}}
			d.stateChan <- queuedState{data: []byte{0xff}}
			d.rumble.Store(0x12345)
			d.effects.Store(&Effects{1})
			d.Neutralize()
			expect, err := neutral.MarshalBinary()
			if err != nil || len(d.stateChan) != 1 || !bytes.Equal((<-d.stateChan).data, expect) {
				t.Fatal("stale input after loss", err)
			}
			if d.IsClosed() || d.RumblePacket() != 0 || d.EffectsPacket() != [32]byte{} {
				t.Fatal("device closed or feedback retained")
			}
		})
	}
}
