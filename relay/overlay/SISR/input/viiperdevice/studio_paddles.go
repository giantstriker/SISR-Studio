//go:build studio

package viiperdevice

import (
	"sync"
	"sync/atomic"
	"time"

	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/ns2pro"
)

// Only four paddle bits cross the DS4 relay's side channel. The reader can
// submit changes, but only the SDL owner may modify the output state or send.
type paddleStream struct {
	mu          sync.Mutex
	pending     atomic.Bool
	enabled     bool
	epoch       uint64
	last        uint8
	at          time.Time
	queue       [32]uint8
	head, count int
	applied     uint8 // SDL producer only
}

// Called on the SDL thread at bind and unbind, never from a Rust worker.
func (d *Device) EnableBridgePaddles(allow bool) {
	p := &d.paddles
	p.mu.Lock()
	defer p.mu.Unlock()
	p.enabled = allow && (d.Type() == DeviceTypeDualSenseEdge || d.Type() == DeviceTypeNS2Pro)
	p.epoch, p.last, p.applied, p.head, p.count = 0, 0, 0, 0, 0
	p.pending.Store(false)
}
func (p *paddleStream) append(keys uint8) {
	if p.last == keys {
		return
	}
	if p.count == len(p.queue) {
		p.head = (p.head + 1) % len(p.queue)
		p.count--
	}
	p.queue[(p.head+p.count)%len(p.queue)] = keys
	p.count++
	p.last = keys
	p.pending.Store(true)
}

func (d *Device) PostBridgePaddles(epoch uint64, keys uint8) bool {
	if d == nil || d.IsClosed() || epoch == 0 || keys > 15 {
		return false
	}
	p := &d.paddles
	p.mu.Lock()
	defer p.mu.Unlock()
	if !p.enabled || epoch < p.epoch || d.IsClosed() {
		return false
	}
	if epoch != p.epoch {
		// Discard any unconsumed input from the previous cable connection,
		// but keep the release if the old press already reached the stream.
		p.head, p.count = 0, 0
		p.last = p.applied
		p.append(0)
		p.epoch = epoch
	}
	p.at = time.Now()
	p.append(keys)
	return true
}

func (d *Device) HasBridgeWork() bool { return d.paddles.pending.Load() }

// Called before unrelated gamepad/sensor sends as well as from the idle loop.
func (d *Device) FlushBridgePaddles() bool {
	p := &d.paddles
	if !p.pending.Load() {
		return false
	}
	p.mu.Lock()
	defer p.mu.Unlock()
	if time.Since(p.at) > 500*time.Millisecond {
		p.head, p.count = 0, 0
		p.last = p.applied
		p.append(0)
	}
	changed := p.count > 0
	for p.count > 0 {
		p.applied = p.queue[p.head]
		p.head = (p.head + 1) % len(p.queue)
		p.count--
		d.queueState(false)
	}
	p.pending.Store(p.applied != 0)
	return changed
}

func (d *Device) marshalState() ([]byte, error) {
	b := d.paddles.applied
	if b != 0 {
		// Marshal a copy. A release must restore the mapped state, not
		// mutate unrelated Steam controls, axes or touch/gyro fields.
		switch s := d.state.(type) {
		case *dualsense.InputState:
			next := *s
			for i, button := range [...]uint32{dualsense.ButtonEdgeL4, dualsense.ButtonEdgeR4, dualsense.ButtonEdgeLFn, dualsense.ButtonEdgeRFn} {
				if b&(1<<i) != 0 {
					next.Buttons |= button
				}
			}
			return next.MarshalBinary()
		case *ns2pro.InputState:
			next := *s
			if b&5 != 0 {
				next.Buttons |= ns2pro.ButtonGL
			}
			if b&10 != 0 {
				next.Buttons |= ns2pro.ButtonGR
			}
			return next.MarshalBinary()
		}
	}
	return d.state.MarshalBinary()
}
