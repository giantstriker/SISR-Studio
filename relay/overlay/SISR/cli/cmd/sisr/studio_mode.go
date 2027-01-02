package sisr

import (
	"context"
	"github.com/Alia5/SISR/cmd"
	"github.com/Alia5/SISR/event/handler/gamepadupdated"
	"github.com/Alia5/SISR/event/handler/sensorupdated"
	"github.com/Alia5/SISR/input"
	"github.com/Alia5/SISR/input/viiperdevice"
	"log/slog"
	"sync/atomic"
	"time"
)

// Only the SDL event thread can inspect gamepad handles or change their output.
type modeRequest struct {
	session  context.Context
	mode     string
	result   chan int
	deadline time.Time
}

var requests = make(chan modeRequest)
var outputActive atomic.Bool
var outputStage atomic.Int32
var feedbackOwner atomic.Pointer[viiperdevice.Device]

func RumblePacket() uint64 {
	if !outputActive.Load() {
		return 0
	}
	return feedbackOwner.Load().RumblePacket()
}

func EffectsPacket() [32]byte {
	if d := feedbackOwner.Load(); outputActive.Load() && d != nil && !d.IsClosed() {
		return d.EffectsPacket()
	}
	return [32]byte{}
}

func CompletedWrites() uint64 { return viiperdevice.CompletedWrites() }

const OutputBufferSize = viiperdevice.OutputBufferSize

func ReadOutput(dst []byte, cursor uint64) int {
	d := feedbackOwner.Load()
	if d == nil || !outputActive.Load() {
		return 0
	}
	n := d.ReadOutput(dst, cursor)
	if feedbackOwner.Load() != d || !outputActive.Load() || d.IsClosed() {
		return 0
	}
	return n
}

// The USB worker only submits a bounded bitmask. SDL validates the live
// pairing again before any output. No SDL pointers cross this API.
func PostBridgePaddles(epoch uint64, keys uint8) bool {
	d := feedbackOwner.Load()
	return d != nil && outputActive.Load() && d.PostBridgePaddles(epoch, keys)
}

// The HID reader supplies values only. The SDL thread owns the report state.
type gordonSample struct {
	pad *viiperdevice.Device
	at  time.Time
	raw [6]int16
}

var gordonLatest atomic.Pointer[gordonSample]

func PostGordonMotion(a, b, c uint32) {
	pad := feedbackOwner.Load()
	if pad == nil || !outputActive.Load() || pad.Type() == viiperdevice.DeviceTypeXbox360 {
		return
	}
	gordonLatest.Store(&gordonSample{pad, time.Now(), [6]int16{int16(a), int16(a >> 16), int16(b), int16(b >> 16), int16(c), int16(c >> 16)}})
}

func (o *outputSession) flushGordon(enabled bool) {
	p := gordonLatest.Swap(nil)
	if !enabled || o.owner == nil || o.output == nil || o.output.Pad == nil {
		o.motionLast = nil
		return
	}
	pad := o.output.Pad
	if p != nil && (p.pad != pad || time.Since(p.at) > 80*time.Millisecond) {
		p = nil
	}
	if p == nil {
		if o.motionLast == nil || time.Since(o.motionLast.at) < 120*time.Millisecond {
			return
		}
		p, o.motionLast = o.motionLast, nil
		if p.pad != pad {
			return
		}
		// A sleeping receiver must not leave a rotation latched.
		clear(p.raw[3:])
	} else {
		o.motionLast = p
	}
	d := o.owner
	d.Lock()
	defer d.Unlock()
	if d.ViiperDevice != pad || !d.GordonMapped() || !d.CheckOutputSource() || pad.IsClosed() {
		o.motionLast = nil
		return
	}
	if sensorupdated.GordonMotion(pad, p.raw) {
		pad.QueueStateSend()
	}
}

func MenuRelease(cursor uint64, key uint32) {
	if d := feedbackOwner.Load(); d != nil && outputActive.Load() {
		d.RequestMenu(cursor, key)
	}
}
func (o *outputSession) flushPaddles() {
	if o.output == nil || o.output.Pad == nil || (!o.output.Pad.HasBridgeWork() && !o.output.Pad.MenuWork()) || o.owner == nil {
		return
	}
	d := o.owner
	d.Lock()
	defer d.Unlock()
	valid := d.ViiperDevice == o.output.Pad && d.CheckOutputSource()
	if o.output.Pad.MenuWork() {
		o.output.Pad.FlushMenu(valid)
	}
	if valid && d.BridgeSource() {
		d.ViiperDevice.FlushBridgePaddles()
	}
}

func OutputStage() int32 { return outputStage.Load() }

func OutputActive() bool { return outputActive.Load() }

func SwitchOutput(mode string) int {
	return SwitchOutputContext(context.Background(), mode)
}

// SwitchOutputContext pins both queue admission and completion to the
// requesting relay. A later SDL loop must never adopt the previous mode.
func SwitchOutputContext(ctx context.Context, mode string) int {
	switch mode {
	case "ns1pro", "ns2pro", "dualshock4", "xbox360", "dualsense", "dualsenseedge":
	default:
		return -1
	}
	if ctx == nil || ctx.Err() != nil {
		return -4
	}
	req := modeRequest{session: ctx, mode: mode, result: make(chan int, 1), deadline: time.Now().Add(7 * time.Second)}
	select {
	case requests <- req:
	case <-ctx.Done():
		return -4
	case <-time.After(2 * time.Second):
		return -2
	}
	select {
	case result := <-req.result:
		if ctx.Err() != nil {
			return -4
		}
		return result
	case <-ctx.Done():
		return -4
	case <-time.After(8 * time.Second):
		return -3
	}
}

// One SDL-thread owner for the entire Studio session. Keep the physical
// controller selected while Steam replaces its XInput slot.
type outputSession struct {
	motionLast  *gordonSample
	pair        input.SteamPair
	owner       *input.Device
	pending     *modeRequest
	next, retry time.Time
	armed       bool
	output      *input.StudioOutput
	idleAt      time.Time
	unattended  bool
	attached    chan *viiperdevice.Device
	failed      chan error
	cancel      context.CancelFunc
	creating    string
	focus       layoutRecovery
	replug      slotRecovery
}

func (o *outputSession) poll(ctx context.Context, c *cmd.SISRContext) {
	o.flushPaddles()
	o.flushGordon(c.Config != nil && c.Config.GyroPassthrough)
	now := time.Now()
	if now.Before(o.next) {
		return
	}
	if o.pending == nil {
		select {
		case req := <-requests:
			// Cancellation and a waiting sender can both be ready when a
			// new loop first polls the channel. Check again before mutation.
			if ctx.Err() != nil || (req.session != nil && req.session.Err() != nil) || !now.Before(req.deadline) {
				req.result <- -4
				return
			}
			o.pending = &req
			c.Config.Lock()
			c.Config.DefaultControllerType = req.mode
			c.Config.Unlock()
			slog.Info("Changing controller output", "mode", req.mode)
		default:
		}
	}
	if o.pending != nil {
		o.next = now.Add(10 * time.Millisecond)
	} else {
		o.next = now.Add(40 * time.Millisecond)
	}
	mode := c.Config.DefaultControllerType
	o.pair.Poll(c.DeviceStore, o.owner, now, c.MotionOnly.Fresh(now))
	if o.owner != nil && o.owner.RealGamepad == nil {
		o.owner = nil
	}
	devices := c.DeviceStore.Devices()
	hasSource := false
	if d := o.owner; d != nil {
		d.Lock()
		hasSource = d.CheckOutputSource()
		d.Unlock()
	}
	// Retain a disconnected Steam slot during recovery unless a new
	// authorized source is actually available.
	if !hasSource {
		for _, d := range devices {
			d.Lock()
			valid := d.CheckOutputSource()
			d.Unlock()
			if valid && (!hasSource || d.SteamVirtualGamepad.ID() < o.owner.SteamVirtualGamepad.ID()) {
				o.owner = d
				hasSource = true
			}
		}
	}
	// Arm the virtual USB controller as soon as any physical/bridge controller is present
	// so pure keyboard/mouse layouts (where Steam creates no XInput slot) still expose Virtual B.
	o.armed = o.armed || hasSource || (len(devices) > 0 && c.ViiperBridge != nil)
	var physical *input.Device
	if o.armed && !hasSource {
		for _, d := range devices {
			if (physical == nil || d == o.replug.returned) && d.PhysicalOnline(now) {
				physical = d
				if d == o.replug.returned {
					break
				}
			}
		}
	}
	if !o.recoverSlot(mode, now, hasSource, len(devices) == 0, physical) {
		o.maintain(ctx, c.ViiperBridge, mode, now)
	}
	var feedback *viiperdevice.Device
	var motionPad *viiperdevice.Device
	if !hasSource && o.output != nil && o.usbModel() == mode {
		motionPad = o.output.Pad
	}
	if c.MotionOnly.Select(physical, motionPad, c.SingleOutput && c.Config.GyroPassthrough, len(devices)) {
		o.idleAt = now.Add(200 * time.Millisecond)
	}
	if o.output != nil {
		if hasSource {
			d := o.owner
			d.Lock()
			fresh := d.ViiperDevice == nil
			if o.output.Bind(d) && (!fresh || gamepadupdated.PrimeOutput(c, d)) {
				feedback = o.output.Pad
			}
			d.Unlock()
		} else {
			if !o.output.Pad.IsClosed() && o.output.Pad.Info().Type == mode && len(devices) > 0 {
				feedback = o.output.Pad
			}
			if !now.Before(o.idleAt) {
				if feedback == nil {
					o.output.Pad.Neutralize()
				} else if !c.MotionOnly.Fresh(now) {
					o.output.Pad.RefreshNeutralInput()
				}
				o.idleAt = now.Add(200 * time.Millisecond)
			}
		}
	}
	ready := feedback != nil && o.usbModel() == mode
	// An idle USB controller can outlive a physical disconnection. Do not
	// replay reports received in that interval onto a new physical pad.
	if len(devices) == 0 && o.output != nil {
		o.unattended = true
	} else if ready && o.unattended {
		feedback.ClearFeedback()
		o.unattended = false
	} else if o.output == nil {
		o.unattended = false
	}
	o.focus.poll(ctx, c, physical != nil, now)
	// Stage 4 is USB readiness, including an idle controller in a keyboard-only
	// layout. ReadOutput reports mapping authorization for each output generation.
	var stage int32 = 1
	if hasSource {
		stage = 3
	} else if len(devices) > 0 {
		stage = 2
	}
	if ready {
		stage = 4
	}
	if outputStage.Swap(stage) != stage {
		slog.Info("Controller output stage", "stage", stage, "mode", mode)
	}
	feedbackOwner.Store(feedback)
	outputActive.Store(ready)
	if req := o.pending; req != nil {
		if ctx.Err() != nil || (req.session != nil && req.session.Err() != nil) {
			req.result <- -4
		} else if ready && hasSource && req.mode == mode {
			req.result <- 1
		} else if !hasSource && o.usbModel() == req.mode {
			// A neutral device was created for this mode, but it is not
			// evidence of an active Steam mapping.
			req.result <- 0
		} else if stage == 1 && o.owner == nil && !o.armed {
			// The selection is stored for the first connection. With no
			// registered pad or retained owner, there is no output to replace.
			req.result <- 0
		} else if now.After(req.deadline) {
			if !hasSource && !o.armed {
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
