//go:build studio && !windows

package input

func noXInputSlots() bool { return false }
