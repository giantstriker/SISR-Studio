package main

import (
	"context"
	"encoding/binary"
	"fmt"
	"io"
	"strings"
	"testing"
	"time"

	"github.com/Alia5/VIIPER/device"
	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns1pro"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/usb"
	"github.com/Alia5/VIIPER/usbip"
)

func newTestRelay(p sourcePad, options *device.CreateOptions) (usb.Device, error) {
	switch p.model {
	case "dualshock4":
		return dualshock4.New(options)
	case "dualsense":
		return dualsense.New(options)
	case "dualsenseedge":
		return dualsense.NewEdge(options)
	case "ns1pro":
		return ns1pro.New(options)
	case "ns2pro":
		return ns2pro.New(options)
	case "xbox360":
		return xbox360.New(options)
	}
	return nil, fmt.Errorf("not a relay: %s", p.model)
}

func TestRelayIdentity(t *testing.T) {
	seen := make(map[string]bool)
	for _, p := range sourcePads {
		t.Run(p.model, func(t *testing.T) {
			if got, ok := sourceFor([]string{"mapped", p.arg}); !ok || got != p || seen[p.arg] {
				t.Fatal(p)
			}
			seen[p.arg] = true
			if _, ok := sourceFor([]string{"mapped", p.arg, "extra"}); ok {
				t.Fatal("ambiguous options")
			}
			d, err := newTestRelay(p, p.options())
			if err != nil {
				t.Fatal(err)
			}
			descriptor := d.GetDescriptor()
			idx := descriptor.Device.ISerialNumber
			if idx == 0 || descriptor.Strings[idx] != p.serial() || descriptor.Device.IDVendor != p.vid || descriptor.Device.IDProduct != p.pid {
				t.Fatalf("actual VID/PID %04x:%04x serial[%d]=%q", descriptor.Device.IDVendor, descriptor.Device.IDProduct, idx, descriptor.Strings[idx])
			}
			normal, err := newTestRelay(p, nil)
			if err != nil {
				t.Fatal(err)
			}
			if p.model == "xbox360" && (descriptor.Device.BcdDevice != device.StudioRelayXboxVersion || normal.GetDescriptor().Device.BcdDevice != 0x114) {
				t.Fatal("only the relay must have the private XInput revision")
			}
			for _, s := range normal.GetDescriptor().Strings {
				if strings.Contains(s, device.StudioRelaySerial) {
					t.Fatal("game-facing USB serial was replaced")
				}
			}
			row := testPad()
			row.VID, row.PID = p.vid, p.pid
			if got, err := matchModel([]imported{row}, 5699, "1-2", p.model); err != nil || !stillOwned([]imported{row}, got) {
				t.Fatal("verified import", got, err)
			}
			row.PID++
			if _, err := matchModel([]imported{row}, 5699, "1-2", p.model); err == nil {
				t.Fatal("wrong model accepted")
			}
			hw := fmt.Sprintf("VID_%04X&PID_%04X", p.vid, p.pid)
			path := "\\\\?\\HID#" + hw + "&MI_00#7&12&0#{abc}"
			id, ok := p.hidInstanceFromPath(path)
			if !ok {
				t.Fatal(path)
			}
			usbID := "USB\\" + hw + "\\" + p.serial()
			bus := "ROOT\\USBIP_WIN2\\UDE"
			if !ancestorsMatchUsbIpSerial(id, []string{usbID, bus}, p.serial()) ||
				ancestorsMatchUsbIpSerial(id, []string{usbID + "0", bus}, p.serial()) ||
				ancestorsMatchUsbIpSerial(id, []string{usbID}, p.serial()) ||
				ancestorsMatchUsbIpSerial(id, []string{"USB\\VID_0000&PID_0000\\" + p.serial(), bus}, p.serial()) {
				t.Fatal("bad relay ancestry", p)
			}
		})
	}
	if len(seen) != 6 {
		t.Fatal(seen)
	}
}

// Same bytes sent by Rust. Check the serialized state and the actual device's
// USB IN response without attaching a controller or changing any driver.
func testRelayFrame(p sourcePad) [64]byte {
	f := [64]byte{1, 0, 128, 255, 129, 0x21, 0x31, 3, 170, 113}
	little := binary.LittleEndian
	for i, num := range []int16{1600, -1600, 3200, 8192, -8192, 4096} {
		little.PutUint16(f[13+i*2:], uint16(num))
	}
	f[35], f[36], f[37], f[38], f[39] = 1, 0x23, 0x41, 0x23, 0x80
	copy(f[59:], "SISR")
	f[63] = 0x7f
	switch p.model {
	case "xbox360":
		f[56] = 1
		for i, v := range []int16{-32768, -1, 1, 32767} {
			little.PutUint16(f[48+i*2:], uint16(v))
		}
	case "ns1pro", "ns2pro":
		f[56] = 2
		for i, v := range []uint16{0, 2047, 2049, 4095} {
			little.PutUint16(f[48+i*2:], v)
		}
	case "dualsense", "dualsenseedge":
		f[56] = 3
		little.PutUint16(f[48:], 1079)
	}
	return f
}

func TestRelayUSB(t *testing.T) {
	for _, p := range sourcePads {
		t.Run(p.model, func(t *testing.T) {
			d, err := newTestRelay(p, p.options())
			if err != nil {
				t.Fatal(err)
			}
			f := testRelayFrame(p)
			wire, err := p.report(f).MarshalBinary()
			if err != nil {
				t.Fatal(err)
			}
			ctx, cancel := context.WithTimeout(context.Background(), 200*time.Millisecond)
			defer cancel()
			read := func(ep uint32) []byte { return d.HandleTransfer(ctx, ep, usbip.DirIn, nil) }
			le := binary.LittleEndian
			switch p.model {
			case "dualshock4":
				var s dualshock4.InputState
				if err := s.UnmarshalBinary(wire); err != nil {
					t.Fatal(err)
				}
				d.(*dualshock4.DualShock4).UpdateInputState(&s)
				b := read(4)
				if len(b) != 64 || b[5] != f[5] || b[6] != f[6] || b[7]&3 != 3 || le.Uint16(b[13:]) != 1600 ||
					b[35]&128 != 0 || b[39]&128 == 0 || string(b[36:39]) != string(f[36:39]) {
					t.Errorf("DS4 output %x", b)
				}
			case "dualsense", "dualsenseedge":
				var s dualsense.InputState
				if err := s.UnmarshalBinary(wire); err != nil {
					t.Fatal(err)
				}
				d.(*dualsense.DualSense).UpdateInputState(&s)
				b := read(4)
				extra := byte(7)
				if p.model == "dualsenseedge" {
					extra |= 0xf0
				}
				if len(b) != 64 || b[8] != f[5] || b[9] != f[6] || b[10] != extra || le.Uint16(b[16:]) != 1638 ||
					int16(le.Uint16(b[18:])) != -1638 || le.Uint16(b[22:]) != 8192 ||
					b[33]&128 != 0 || b[37]&128 == 0 || le.Uint16(b[34:])&4095 != 0x123 || le.Uint16(b[35:])>>4 != 1079 {
					t.Errorf("DS5 output %x", b)
				}
			case "xbox360":
				var s xbox360.InputState
				if err := s.UnmarshalBinary(wire); err != nil {
					t.Fatal(err)
				}
				d.(*xbox360.Xbox360).UpdateInputState(s)
				b := read(1)
				want := uint16(xbox360.ButtonA | xbox360.ButtonLShoulder | xbox360.ButtonGuide | xbox360.ButtonBack | xbox360.ButtonStart | 9)
				if len(b) != 20 || le.Uint16(b[2:]) != want || b[4] != 170 || b[5] != 113 || string(b[6:14]) != string(f[48:56]) {
					t.Errorf("XInput output %x", b)
				}
			case "ns1pro", "ns2pro":
				var s ns2pro.InputState
				if err := s.UnmarshalBinary(wire); err != nil {
					t.Fatal(err)
				}
				want := uint32(ns2pro.ButtonB | ns2pro.ButtonL | ns2pro.ButtonHome | ns2pro.ButtonMinus | ns2pro.ButtonPlus | ns2pro.ButtonUp | ns2pro.ButtonRight | ns2pro.ButtonZL | ns2pro.ButtonZR | ns2pro.ButtonCapture)
				if p.model == "ns2pro" {
					want |= ns2pro.ButtonGL | ns2pro.ButtonGR | ns2pro.ButtonC
					if s.GyroX != 1638 || s.GyroY != -3277 || s.GyroZ != -1638 || s.AccelX != 4096 || s.AccelY != -2048 || s.AccelZ != -4096 {
						t.Fatal(s)
					}
					d.(*ns2pro.NS2Pro).UpdateInputState(s)
				} else {
					if s.GyroX != -2857 || s.GyroY != -1429 || s.GyroZ != -1429 || s.AccelX != -2048 || s.AccelY != -4096 || s.AccelZ != -4096 {
						t.Fatal(s)
					}
					d.(*ns1pro.NS1Pro).UpdateInputState(&s)
				}
				if s.Buttons != want {
					t.Errorf("Nintendo buttons: got %x, want %x", s.Buttons, want)
				}
				b := read(1)
				if len(b) < 12 || le.Uint16(b[6:])&4095 != 0 || le.Uint16(b[7:])>>4 != 2047 || le.Uint16(b[9:])&4095 != 2049 || le.Uint16(b[10:])>>4 != 4095 {
					t.Errorf("Nintendo output %x", b)
				}
			}
		})
	}
}

func TestRelayAlwaysReleases(t *testing.T) {
	for _, p := range sourcePads {
		frames := make(chan rawPacket, 2)
		frames <- rawPacket{frame: testRelayFrame(p)}
		frames <- rawPacket{err: io.EOF}
		count := 0
		var last [64]byte
		err := pumpSource(context.Background(), frames, nil, func(f [64]byte) error { count++; last = f; return nil }, time.Second, time.Second)
		if err != nil || count != 2 || last != [64]byte{} {
			t.Fatal(p, err, count)
		}
		switch s := p.report(last).(type) {
		case *dualshock4.InputState:
			if s.Buttons != 0 || s.Touch1Active || s.Touch2Active {
				t.Fatal(p, s)
			}
		case *dualsense.InputState:
			if s.Buttons != 0 || s.Touch1Active || s.Touch2Active {
				t.Fatal(p, s)
			}
		case *ns2pro.InputState:
			if s.Buttons != 0 || s.LX != ns2pro.StickCenter || s.RY != ns2pro.StickCenter {
				t.Fatal(p, s)
			}
		case *xbox360.InputState:
			if s.Buttons != 0 || s.LX != 0 || s.RY != 0 {
				t.Fatal(p, s)
			}
		default:
			t.Fatal(p)
		}
	}
}
