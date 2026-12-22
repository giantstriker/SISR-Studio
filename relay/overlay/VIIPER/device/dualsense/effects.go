package dualsense

// USB report 0x02 contains the 47-byte DS5EffectsState_t plus optional
// padding to the advertised 64-byte report. This interface has no audio
// endpoint. Improved rumble is an HID effect, not a PCM haptic stream.
func (d *DualSense) deliverOutput(out []byte) bool {
	if len(out) < 48 || len(out) > OutputReportSize || out[0] != ReportIDOutput {
		return false
	}
	d.mtx.Lock()
	callback := d.outputFunc
	d.mtx.Unlock()
	// Writing the in-process pipe can block. Never hold the input lock here.
	if callback != nil {
		callback(parseOutputReport(out))
	}
	return true
}

func parseOutputReport(out []byte) OutputState {
	var f OutputState
	// Offsets include the report ID. SDL_hidapi_ps5.c uses enable byte 3
	// bit 2 for improved emulation and enable byte 1 bit 0 for legacy.
	// Bit 1 alone switches away from audio and does not enable either motor.
	if out[1]&0x01 != 0 || out[39]&0x04 != 0 {
		f.UpdateFlags |= UpdateFlagRumble
		if out[39]&0x04 != 0 {
			f.UpdateFlags |= UpdateFlagEnhancedRumble
		}
		f.RumbleSmall, f.RumbleLarge = out[3], out[4]
	} else if (out[1] == 0 || out[1] == 2) && out[2] == 0 && out[39] == 0 &&
		out[3] == 0 && out[4] == 0 {
		// SDL's explicit stop restores audio haptics by clearing emulation
		// bits. An LED or trigger-only packet must never cancel active rumble.
		f.UpdateFlags |= UpdateFlagRumble
	}
	if out[1]&0x04 != 0 {
		f.UpdateFlags |= UpdateFlagRightTrigger
		copy(f.RightTrigger[:], out[11:22])
	}
	if out[1]&0x08 != 0 {
		f.UpdateFlags |= UpdateFlagLeftTrigger
		copy(f.LeftTrigger[:], out[22:33])
	}
	if out[2]&0x04 != 0 {
		f.LedRed, f.LedGreen, f.LedBlue = out[45], out[46], out[47]
	}
	if out[2]&0x10 != 0 {
		f.PlayerLeds = out[44]
	}
	return f
}
