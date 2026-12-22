//go:build studio

package viiperdevice

import (
	"bufio"
	"bytes"
	"context"
	"encoding/binary"
	"testing"

	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/usbip"
)

func TestStudioEffectsSnapshot(t *testing.T) {
	d := testPad(t)
	pad, err := dualsense.NewEdge(nil)
	if err != nil {
		t.Fatal(err)
	}
	pad.SetOutputCallback(func(f dualsense.OutputState) {
		wire, err := f.MarshalBinary()
		if err != nil {
			t.Fatal(err)
		}
		frame, err := readDualSenseFeedback(bufio.NewReader(bytes.NewReader(wire)))
		if err != nil {
			t.Fatal(err)
		}
		d.CaptureRumble(frame)
	})
	out := make([]byte, 48)
	send := func() [32]byte {
		pad.HandleTransfer(context.Background(), 3, usbip.DirOut, out)
		return d.EffectsPacket()
	}
	out[0], out[1], out[11], out[21] = 2, 4, 0x21, 0x17
	r := send()
	if binary.LittleEndian.Uint64(r[:]) == 0 || r[8] != 4 || r[9] != 0x21 || r[19] != 0x17 || r[20] != 0 || d.RumblePacket() != 0 {
		t.Fatalf("right: %x", r)
	}
	out[1], out[22], out[32] = 8, 0x25, 0x54
	both := send()
	if both[8] != 12 || !bytes.Equal(r[9:20], both[9:20]) || both[20] != 0x25 || both[30] != 0x54 || both[31] != 0 ||
		binary.LittleEndian.Uint64(r[:]) == binary.LittleEndian.Uint64(both[:]) {
		t.Fatalf("combined: %x", both)
	}
	out[1], out[2] = 0, 4
	if send() != both || d.RumblePacket() != 0 {
		t.Fatal("LED-only update changed effects")
	}
	out[1], out[2], out[3], out[4], out[39] = 2, 0, 7, 90, 4
	if send() != both || uint16(d.RumblePacket()) != 7<<8|90 {
		t.Fatal("enhanced rumble lost or overwrote effects")
	}
	motors := d.RumblePacket()
	clear(out[1:])
	out[1], out[11] = 4, 5
	stop := send()
	if stop[8] != 12 || stop[9] != 5 || stop[19] != 0 || stop[20] != 0x25 || d.RumblePacket() != motors {
		t.Fatalf("stop: %x", stop)
	}
	if again := send(); again == stop || !bytes.Equal(again[8:], stop[8:]) {
		t.Fatal("repeated effect lost its sequence")
	}
	if err = d.Close(); err != nil {
		t.Fatal(err)
	}
	if send() != [32]byte{} || testPad(t).EffectsPacket() != [32]byte{} {
		t.Fatal("stale effects after unplug")
	}
}
