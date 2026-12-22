package dualsense

import (
	"bytes"
	"context"
	"io"
	"testing"

	"github.com/Alia5/VIIPER/internal/server/api"
	"github.com/Alia5/VIIPER/usbip"
)

func TestOutputReportsBothModels(t *testing.T) {
	// Open the standard model after Edge to catch a shared descriptor map.
	for _, model := range []struct {
		name    string
		pid     uint16
		product string
		mac     byte
		serial  string
	}{
		{"dualsenseedge", 0x0df2, "DualSense Edge Wireless Controller", 0xfe, "E55E01GTD1190A500"},
		{"dualsense", 0x0ce6, "DualSense Wireless Controller", 0xfa, "E55701GTD1190A500"},
	} {
		t.Run(model.name, func(t *testing.T) {
			dev, err := api.GetRegistration(model.name).CreateDevice(nil)
			if err != nil {
				t.Fatal(err)
			}
			d := dev.(*DualSense)
			if desc := d.GetDescriptor(); desc.Device.IDProduct != model.pid || desc.Strings[2] != model.product {
				t.Fatal("unexpected product descriptor")
			}
			if d.metaState.SerialNumber != model.serial || !bytes.Equal(d.featureReportPairing()[1:7], []byte{0, 0x92, 0xcf, 0x9c, model.mac, 0xa5}) {
				t.Fatal("changed pairing identity")
			}
			var got []OutputState
			d.SetOutputCallback(func(f OutputState) {
				b, err := f.MarshalBinary()
				if err != nil || len(b) != 29 {
					t.Fatalf("feedback length %d: %v", len(b), err)
				}
				var copyOf OutputState
				if copyOf.UnmarshalBinary(b[:28]) != io.ErrUnexpectedEOF {
					t.Fatal("short stream frame accepted")
				}
				if err := copyOf.UnmarshalBinary(b); err != nil || copyOf != f {
					t.Fatalf("feedback round trip: %+v, %v", copyOf, err)
				}
				got = append(got, copyOf)
			})
			ctx := context.Background()
			send := func(b []byte) { d.HandleTransfer(ctx, 3, usbip.DirOut, b) }
			var out [64]byte
			out[0], out[1], out[2] = 2, 0x0e, 0x14
			out[3], out[4], out[39] = 31, 191, 4
			out[44], out[45], out[46], out[47] = 9, 10, 11, 12
			for i := 11; i < 33; i++ {
				out[i] = byte(i)
			}
			send(out[:])
			if len(got) != 1 || got[0].UpdateFlags != 0x0f || got[0].RumbleLarge != 191 || got[0].RumbleSmall != 31 ||
				got[0].PlayerLeds != 9 || got[0].LedRed != 10 || got[0].LedGreen != 11 || got[0].LedBlue != 12 ||
				!bytes.Equal(got[0].RightTrigger[:], out[11:22]) || !bytes.Equal(got[0].LeftTrigger[:], out[22:33]) {
				t.Fatalf("USB combined report: %+v", got)
			}
			out[1], out[39] = 8, 0
			if _, ok := d.HandleControl(0x21, 9, 0x202, 0, 48, out[:48]); !ok || len(got) != 2 ||
				got[1].UpdateFlags != 8 || got[1].RightTrigger != [11]byte{} || got[1].LeftTrigger != got[0].LeftTrigger ||
				got[1].RumbleLarge != 0 || got[1].RumbleSmall != 0 {
				t.Fatalf("control transfer changed disabled fields: %+v", got)
			}
			out[1] = 0
			send(out[:48])
			if len(got) != 3 || got[2].UpdateFlags != 0 {
				t.Fatal("lightbar-only report changed effects")
			}
			clear(out[1:])
			send(out[:])
			if len(got) != 4 || got[3] != (OutputState{UpdateFlags: UpdateFlagRumble}) {
				t.Fatal("SDL stop missing")
			}
			send(out[:47])
			send(make([]byte, 65))
			d.HandleTransfer(ctx, 2, usbip.DirOut, out[:])
			out[0] = 0x31
			send(out[:])
			if _, ok := d.HandleControl(0x21, 9, 0x202, 0, 64, out[:]); ok || len(got) != 4 {
				t.Fatal("invalid report published")
			}
		})
	}
}
