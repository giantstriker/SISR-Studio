//go:build studio && windows

package input

import (
	"unsafe"

	"golang.org/x/sys/windows"
)

var gamepadCapabilities = windows.NewLazySystemDLL("xinput1_4.dll").NewProc("XInputGetCapabilities")

// The recovery timer is the only caller. Query presence (no input reads or
// motor commands) and keep SDL alive only when all four slots are absent.
func noXInputSlots() bool {
	if gamepadCapabilities.Find() != nil {
		return false
	}
	var caps [5]uint32 // 20 bytes, XINPUT_CAPABILITIES, output only
	for i := uintptr(0); i < 4; i++ {
		status, _, _ := gamepadCapabilities.Call(i, 0, uintptr(unsafe.Pointer(&caps)))
		if status != uintptr(windows.ERROR_DEVICE_NOT_CONNECTED) {
			return false
		}
	}
	return true
}
