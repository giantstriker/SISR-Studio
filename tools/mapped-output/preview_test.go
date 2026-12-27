package main

import (
	"encoding"
	"encoding/binary"
	"github.com/Alia5/SISR/input/viiperdevice"
	"github.com/Alia5/VIIPER/device/xbox360"
	"io"
	"testing"
)

func TestPreviewOnlyAfterSuccessfulStandaloneWrites(t *testing.T) {
	s := state{Buttons: xbox360.ButtonA | xbox360.ButtonDPadRight, LT: 40, LY: 16384}
	if startObserver(io.Discard, "xbox360", "") != nil {
		t.Fatal("observer without owner")
	}
	for kind, frame := range map[viiperdevice.Type]encoding.BinaryMarshaler{
		viiperdevice.DeviceTypeXbox360: &s, viiperdevice.DeviceTypeDualShock4: psFrame(s), viiperdevice.DeviceTypeNS2Pro: nsFrame(s),
	} {
		o := &observer{kind: kind, owner: 9, pending: make(chan [24]byte, 2)}
		reader, writer := io.Pipe()
		reader.Close()
		if o.submit(writer, frame) == nil || len(o.pending) != 0 {
			t.Fatal("failed write reported")
		}
		for range 128 {
			if err := o.submit(io.Discard, frame); err != nil {
				t.Fatal(err)
			}
		}
		for i := 127; i <= 128; i++ {
			b := <-o.pending
			if b[0] != 1 || b[2] != 1 || binary.LittleEndian.Uint32(b[4:]) != 9 || binary.LittleEndian.Uint32(b[8:]) != uint32(i) ||
				binary.LittleEndian.Uint32(b[12:]) != 1|1<<14|1<<15 || int16(binary.LittleEndian.Uint16(b[18:])) != -16384 {
				t.Fatalf("%s: %x", kind, b)
			}
		}
	}
}
