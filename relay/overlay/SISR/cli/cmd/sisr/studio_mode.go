package sisr

import (
	"context"
	"github.com/Alia5/SISR/cmd"
	"github.com/Alia5/SISR/event/handler"
	"github.com/Alia5/SISR/input"
	"log/slog"
	"sync/atomic"
	"time"
)

// Only the SDL event thread can inspect gamepad handles or change their output.
type modeRequest struct {
	mode     string
	result   chan int
	deadline time.Time
}

var requests = make(chan modeRequest)
var outputActive atomic.Bool

func OutputActive() bool { return outputActive.Load() }

func SwitchOutput(mode string) int {
	switch mode {
	case "ns2pro", "dualshock4", "xbox360":
	default:
		return -1
	}
	req := modeRequest{mode: mode, result: make(chan int, 1), deadline: time.Now().Add(7 * time.Second)}
	select {
	case requests <- req:
	case <-time.After(2 * time.Second):
		return -2
	}
	select {
	case result := <-req.result:
		return result
	case <-time.After(8 * time.Second):
		return -3
	}
}

// One SDL-thread owner for the entire Studio session. Keep the physical
// controller selected while Steam replaces its XInput slot.
type outputSession struct {
	pair        input.SteamPair
	owner       *input.Device
	pending     *modeRequest
	next, retry time.Time
}

func (o *outputSession) poll(ctx context.Context, c *cmd.SISRContext) {
	now := time.Now()
	if now.Before(o.next) {
		return
	}
	o.next = now.Add(40 * time.Millisecond)
	if o.pending == nil {
		select {
		case req := <-requests:
			o.pending = &req
			c.Config.Lock()
			c.Config.DefaultControllerType = req.mode
			c.Config.Unlock()
			slog.Info("Changing controller output", "mode", req.mode)
		default:
		}
	}
	mode := c.Config.DefaultControllerType
	if o.owner != nil && o.owner.RealGamepad == nil {
		o.owner = nil
	}
	if o.owner == nil {
		for _, d := range c.DeviceStore.Devices() {
			d.Lock()
			valid := d.CheckOutputSource()
			d.Unlock()
			if !valid {
				continue
			}
			if o.owner == nil || d.SteamVirtualGamepad.ID() < o.owner.SteamVirtualGamepad.ID() {
				o.owner = d
			}
		}
	}
	o.pair.Poll(c.DeviceStore, o.owner, now)
	ready, hasSource := false, false
	if d := o.owner; d != nil {
		d.Lock()
		hasSource = d.CheckOutputSource()
		if gp := d.SteamVirtualGamepad; hasSource {
			if v := d.ViiperDevice; v != nil {
				if !v.IsClosed() && v.Info().Type == mode {
					ready = true
				} else {
					_ = v.Close()
					d.ViiperDevice = nil
					o.retry = now.Add(350 * time.Millisecond)
				}
			}
			if !ready && now.After(o.retry) && c.ViiperBridge.Ready() && !c.ViiperBridge.IsCreateDeviceScheduled(gp.ID()) {
				handler.CreateViiperDevice(ctx, c, gp.ID(), d)
				o.retry = now.Add(500 * time.Millisecond)
			}
		}
		d.Unlock()
	}
	outputActive.Store(ready)
	if req := o.pending; req != nil {
		if ready {
			req.result <- 1
		} else if now.After(req.deadline) {
			if !hasSource {
				req.result <- 0
			} else {
				req.result <- -4
			}
		} else {
			return
		}
		o.pending = nil
	}
}
