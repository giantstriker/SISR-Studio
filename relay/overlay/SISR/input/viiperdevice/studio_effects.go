//go:build studio

package viiperdevice

import (
	"encoding"
	"encoding/binary"
	"sync/atomic"

	"github.com/Alia5/VIIPER/device/dualsense"
)

// Effects is an immutable, per-device snapshot shared with the Rust reader.
// Bytes 0..7: nonzero LE sequence. Byte 8: valid sides (R2=4, L2=8).
// Bytes 9..19: R2. Bytes 20..30: L2. Byte 31: reserved zero.
type Effects [32]byte

var effectSequence atomic.Uint64

// CaptureRumble is the single writer for each stream. A short R2/L2 burst
// between display ticks must not lose the update for either side. Empty
// frames, lightbar changes and ordinary rumble cannot renew trigger effects.
func (d *Device) captureEffects(frame encoding.BinaryUnmarshaler) {
	f, ok := frame.(*dualsense.OutputState)
	if !ok || f == nil {
		return
	}
	const mask = dualsense.UpdateFlagRightTrigger | dualsense.UpdateFlagLeftTrigger
	sides := f.UpdateFlags & mask
	if sides == 0 {
		return
	}
	var next Effects
	if previous := d.effects.Load(); previous != nil {
		next = *previous
	}
	seq := effectSequence.Add(1)
	if seq == 0 {
		seq = effectSequence.Add(1)
	}
	binary.LittleEndian.PutUint64(next[:8], seq)
	next[8] |= sides
	if sides&dualsense.UpdateFlagRightTrigger != 0 {
		copy(next[9:20], f.RightTrigger[:])
	}
	if sides&dualsense.UpdateFlagLeftTrigger != 0 {
		copy(next[20:31], f.LeftTrigger[:])
	}
	d.effects.Store(&next)
}

func (d *Device) EffectsPacket() [32]byte {
	if d != nil {
		if last := d.effects.Load(); last != nil && !d.IsClosed() {
			return *last
		}
	}
	return [32]byte{}
}
