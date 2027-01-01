package main

import (
	"encoding"
	"encoding/binary"
	"fmt"
	"time"

	"github.com/Alia5/VIIPER/device"
	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
	_ "github.com/Alia5/VIIPER/device/ns1pro"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/viiperclient"
)

// Each process owns exactly one relay. A change to the game-facing device
// must never influence this table or cause a second unverified import.
type sourcePad struct {
	arg, model string
	vid, pid   uint16
}

var sourcePads = [...]sourcePad{
	{"--source-xbox", "xbox360", 0x045e, 0x028e},
	{"--source-ds4", "dualshock4", 0x054c, 0x09cc},
	{"--source-ns2", "ns2pro", 0x057e, 0x2069},
	{"--source-ds", "dualsense", 0x054c, 0x0ce6},
	{"--source-edge", "dualsenseedge", 0x054c, 0x0df2},
	{"--source-ns", "ns1pro", 0x057e, 0x2009},
}

func sourceFor(args []string) (sourcePad, bool) {
	if len(args) == 2 {
		for _, p := range sourcePads {
			if p.arg == args[1] {
				return p, true
			}
		}
	}
	return sourcePad{}, false
}

func (p sourcePad) serial() string {
	if p.model == "dualshock4" {
		return sourceDS4Serial
	}
	return device.StudioRelaySerial
}

func (p sourcePad) options() *device.CreateOptions {
	if p.model == "dualshock4" {
		return sourceDS4Options()
	}
	return &device.CreateOptions{DeviceSpecific: fmt.Sprintf(`{"serial_number":%q}`, p.serial())}
}

// Private DS4 stream only. Preserve the wrapping 16-bit hardware clock.
// The validity byte distinguishes synthetic releases from a real zero tick.
type timedDS4 struct {
	encoding.BinaryMarshaler
	clock [3]byte
}

func (s timedDS4) MarshalBinary() ([]byte, error) {
	b, err := s.BinaryMarshaler.MarshalBinary()
	if err != nil {
		return nil, err
	}
	return append(b, s.clock[:]...), nil
}

func (p sourcePad) writer(stream *viiperclient.DeviceStream) func([64]byte) error {
	return func(f [64]byte) error {
		if err := stream.SetWriteDeadline(time.Now().Add(250 * time.Millisecond)); err != nil {
			return err
		}
		state := p.report(f)
		if state == nil {
			return fmt.Errorf("unknown private source %q", p.model)
		}
		if p.model == "dualshock4" {
			state = timedDS4{state, [3]byte{f[10], f[11], f[0]}}
		}
		return stream.WriteBinary(state)
	}
}

// Only a release synthesized by the pump has ID zero. Studio's private pipe
// uses a normalized DS4 body; a tagged tail preserves native axes and keys
// that have no representation on a DS4. No raw tail is sent over USB.
func (p sourcePad) report(f [64]byte) encoding.BinaryMarshaler {
	if f[0] == 0 {
		switch p.model {
		case "dualshock4":
			return dualshock4.NewInputState()
		case "dualsense", "dualsenseedge":
			return dualsense.NewInputState()
		case "xbox360":
			return xbox360.NewInputState()
		case "ns1pro", "ns2pro":
			return ns2pro.NewInputState()
		}
		return nil
	}
	d := rawDS4Frame(f)
	tagged := string(f[59:63]) == "SISR"
	extra := byte(0)
	if tagged {
		extra = f[63]
	}
	switch p.model {
	case "dualshock4":
		return d
	case "dualsense", "dualsenseedge":
		// DS4 PS/touch clicks occupy the two low bits. The DS5 wire
		// encoding places these in the third button byte.
		b := uint32(d.Buttons&0xfff0) | uint32(d.Buttons&3)<<16
		if extra&16 != 0 {
			b |= dualsense.ButtonMicMute
		}
		if p.model == "dualsenseedge" {
			b |= uint32(extra&3)<<22 | uint32((extra>>2)&3)<<20
		}
		y := func(v uint16) uint16 { return uint16(min((uint32(v)*1070+460)/920, 1079)) }
		ds := &dualsense.InputState{
			LX: d.LX, LY: d.LY, RX: d.RX, RY: d.RY, L2: d.L2, R2: d.R2, Buttons: b, DPad: d.DPad,
			Touch1Active: d.Touch1Active, Touch2Active: d.Touch2Active,
			Touch1X: d.Touch1X, Touch1Y: y(d.Touch1Y), Touch2X: d.Touch2X, Touch2Y: y(d.Touch2Y),
			GyroX: scale(d.GyroX, 128, 125), GyroY: scale(d.GyroY, 128, 125), GyroZ: scale(d.GyroZ, 128, 125),
			AccelX: d.AccelX, AccelY: d.AccelY, AccelZ: d.AccelZ,
		}
		if tagged && f[56] == 3 {
			ds.Touch1Y = min(binary.LittleEndian.Uint16(f[48:]), 1079)
			ds.Touch2Y = min(binary.LittleEndian.Uint16(f[50:]), 1079)
		}
		return ds
	case "xbox360":
		s := sourceXInput(d)
		if tagged && f[56] == 1 {
			read := binary.LittleEndian.Uint16
			s.LX, s.LY, s.RX, s.RY = int16(read(f[48:])), int16(read(f[50:])), int16(read(f[52:])), int16(read(f[54:]))
		}
		return &s
	case "ns1pro", "ns2pro":
		n := nsFrame(sourceXInput(d))
		if tagged && f[56] == 2 {
			read := binary.LittleEndian.Uint16
			n.LX, n.LY, n.RX, n.RY = read(f[48:])&4095, read(f[50:])&4095, read(f[52:])&4095, read(f[54:])&4095
		}
		if extra&64 != 0 || (extra&32 == 0 && d.Buttons&dualshock4.ButtonTouchpadClick != 0) {
			n.Buttons |= ns2pro.ButtonCapture
		}
		// Invert usb_transport's calibrated axes, including the two
		// different Nintendo frames and their distinct factory scales.
		if p.model == "ns2pro" {
			if extra&1 != 0 {
				n.Buttons |= ns2pro.ButtonGL
			}
			if extra&2 != 0 {
				n.Buttons |= ns2pro.ButtonGR
			}
			if extra&32 != 0 {
				n.Buttons |= ns2pro.ButtonC
			}
			n.GyroX, n.GyroY, n.GyroZ = scale(d.GyroX, 128, 125), scale(d.GyroZ, -128, 125), scale(d.GyroY, 128, 125)
			n.AccelX, n.AccelY, n.AccelZ = scale(d.AccelX, 1, 2), scale(d.AccelZ, -1, 2), scale(d.AccelY, 1, 2)
		} else {
			n.GyroX, n.GyroY, n.GyroZ = scale(d.GyroZ, -13371, 936*16), scale(d.GyroX, -13371, 936*16), scale(d.GyroY, 13371, 936*16)
			n.AccelX, n.AccelY, n.AccelZ = scale(d.AccelZ, -1, 2), scale(d.AccelX, -1, 2), scale(d.AccelY, 1, 2)
		}
		return n
	}
	return nil
}

func scale(v int16, numerator, denominator int32) int16 {
	r := int32(v) * numerator
	if r < 0 {
		r -= denominator / 2
	} else {
		r += denominator / 2
	}
	return int16(max(-32768, min(32767, r/denominator)))
}

func sourceXInput(d *dualshock4.InputState) state {
	buttons := uint32(d.DPad & 15)
	for _, m := range [...]struct {
		key  uint16
		mask uint32
	}{
		{dualshock4.ButtonOptions, xbox360.ButtonStart}, {dualshock4.ButtonShare, xbox360.ButtonBack},
		{dualshock4.ButtonL3, xbox360.ButtonLThumb}, {dualshock4.ButtonR3, xbox360.ButtonRThumb},
		{dualshock4.ButtonL1, xbox360.ButtonLShoulder}, {dualshock4.ButtonR1, xbox360.ButtonRShoulder},
		{dualshock4.ButtonPS, xbox360.ButtonGuide}, {dualshock4.ButtonCross, xbox360.ButtonA},
		{dualshock4.ButtonCircle, xbox360.ButtonB}, {dualshock4.ButtonSquare, xbox360.ButtonX},
		{dualshock4.ButtonTriangle, xbox360.ButtonY},
	} {
		if d.Buttons&m.key != 0 {
			buttons |= m.mask
		}
	}
	y := func(v int8) int16 { return int16(min(32767, -int(v)*256)) }
	return state{Buttons: buttons, LT: d.L2, RT: d.R2, LX: int16(d.LX) << 8, LY: y(d.LY), RX: int16(d.RX) << 8, RY: y(d.RY)}
}
