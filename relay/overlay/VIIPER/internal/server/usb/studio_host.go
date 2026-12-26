//go:build studio

package usb

import (
	"context"
	"sync"
)

// Windows can close a USB/IP import without removing the exported device.
// Associate its lifetime with the exact bus-device context. IDs may be
// reused immediately, so a late close must never remove a device by ID.
type hostLifetime struct {
	ctx          context.Context
	disconnected context.CancelFunc
}

var hosts sync.Map

func watchHost(life context.Context) *hostLifetime {
	ctx, cancel := context.WithCancel(life)
	candidate := &hostLifetime{ctx: ctx, disconnected: cancel}
	if previous, loaded := hosts.LoadOrStore(life, candidate); loaded {
		cancel()
		return previous.(*hostLifetime)
	}
	context.AfterFunc(life, func() { hosts.CompareAndDelete(life, candidate) })
	return candidate
}

// StudioHost also observes a disconnect that preceded the control pipe.
func StudioHost(life context.Context) context.Context { return watchHost(life).ctx }

func endStudioHost(life context.Context) {
	if life.Err() == nil {
		watchHost(life).disconnected()
	}
}
