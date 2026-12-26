//go:build studio

package viiperdevice

import (
	"encoding"
	"sync/atomic"

	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
)

// The sequence is process-wide, but the last packet belongs to one USB device.
// A late callback can never publish its motors on a replacement device.
var feedbackSequence atomic.Uint64

// CaptureRumble is called by the sole feedback consumer of this stream.
// Every valid update gets an event number, including repeats and motor stops.
func (d *Device) CaptureRumble(frame encoding.BinaryUnmarshaler) uint64 {
	if d == nil || d.IsClosed() {
		return 0
	}
	d.captureEffects(frame)
	strong, weak, ok := motors(frame)
	if x, yes := frame.(*ns2pro.OutputState); yes && d.deviceInfo != nil && d.Type() == DeviceTypeNS1Pro {
		strong, weak, ok = pro1Motors(x)
	}
	if !ok {
		return 0
	}
	seq := feedbackSequence.Add(1) & ((1 << 48) - 1)
	if seq == 0 {
		seq = feedbackSequence.Add(1) & ((1 << 48) - 1)
	}
	packet := seq<<16 | uint64(weak)<<8 | uint64(strong)
	d.rumble.Store(packet)
	return packet
}

// RumblePacket is a non-consuming snapshot. A closed stream is always silent.
func (d *Device) RumblePacket() uint64 {
	if d == nil || d.IsClosed() {
		return 0
	}
	return d.rumble.Load()
}

func motors(frame encoding.BinaryUnmarshaler) (strong, weak uint8, ok bool) {
	switch x := frame.(type) {
	case *xbox360.XRumbleState:
		if x != nil {
			return x.LeftMotor, x.RightMotor, true
		}
	case *dualshock4.OutputState:
		if x != nil && x.UpdateFlags&dualshock4.UpdateFlagRumble != 0 {
			return x.RumbleLarge, x.RumbleSmall, true
		}
	case *dualsense.OutputState:
		if x != nil && x.UpdateFlags&dualsense.UpdateFlagRumble != 0 {
			return x.RumbleLarge, x.RumbleSmall, true
		}
	case *ns2pro.OutputState:
		if x != nil && x.Flags&ns2pro.OutputFlagRumble != 0 {
			ls, lw, left := switchMotors(x.LeftRumble)
			rs, rw, right := switchMotors(x.RightRumble)
			// Each actuator carries BOTH frequency bands. SDL duplicates the
			// sample for a Pro pad. Merge independent sides without adding them.
			if left && right {
				return max(ls, rs), max(lw, rw), true
			}
		}
	}
	return 0, 0, false
}

// Inverse of SDL_hidapi_switch2.c EncodeHDRumble. The first byte is the
// 5-byte sample length and sequence, not amplitude. Ignore other encodings.
// Each amplitude is stored as 10 bits. SDL clamps to 29000 before packing.
func switchMotors(side [16]byte) (strong, weak uint8, ok bool) {
	if side == [16]byte{} {
		return 0, 0, true
	}
	if side[0]>>4 != 5 {
		return 0, 0, false
	}
	low := int(side[5])<<2 | int(side[4]>>6)
	high := int(side[3]&15)<<6 | int(side[2]>>2)
	// Each stored value represents a 64-wide interval. Decode its midpoint
	// before rounding, so all 256 SDL levels (level * 257) survive the trip.
	const full = 29000
	amplitude := func(a int) uint8 {
		return uint8(min(255, ((a*64+32)*255+full/2)/full))
	}
	return amplitude(low), amplitude(high), true
}

// Pro 1 shares the wire envelope, not the Pro 2 sample encoding.
// Normalize amplitude indices (0..100), ignoring the frequency bits.
func pro1Motors(x *ns2pro.OutputState) (uint8, uint8, bool) {
	if x == nil || x.Flags&ns2pro.OutputFlagRumble == 0 {
		return 0, 0, false
	}
	var lo, hi int
	for _, s := range [2][16]byte{x.LeftRumble, x.RightRumble} {
		if s[3] >= 0x40 {
			lo = max(lo, 2*(int(s[3])-64)+int(s[2]>>7))
		}
		hi = max(hi, int(s[1]>>1))
	}
	return uint8(min(255, (lo*255+50)/100)), uint8(min(255, (hi*255+50)/100)), true
}
