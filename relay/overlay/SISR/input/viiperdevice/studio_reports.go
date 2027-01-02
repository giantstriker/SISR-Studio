//go:build studio

package viiperdevice

import (
	"encoding/binary"
	"sync"
	"sync/atomic"

	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
)

// Telemetry for the one local VIIPER stream. A complete write proves submission,
// never receipt by a game. No SDL calls or pointers into mutable controller state.
const (
	reportSize       = 24
	reportCount      = 64
	OutputBufferSize = reportSize * reportCount
)

type queuedState struct {
	data       []byte
	generation uint32
	// Neutralization precedes even a rapid rebind to the same USB device.
	release bool
}
type padReport struct {
	model byte
	keys  uint32
	axes  [4]int16
}

type reportHistory struct {
	mu         sync.Mutex
	generation atomic.Uint32
	mapped     bool
	serial     uint32
	count      int
	frames     [reportCount]padReport
}

var generationID atomic.Uint32
var completedWrites atomic.Uint64

func CompletedWrites() uint64 { return completedWrites.Load() }

// A fresh binding on the same USB device is a new input generation, too.
// Preserve the generation across the 200ms neutral keepalives.
func (d *Device) SetOutputMapped(mapped bool) {
	h := &d.reports
	h.mu.Lock()
	defer h.mu.Unlock()
	if h.generation.Load() != 0 && h.mapped == mapped {
		return
	}
	id := generationID.Add(1)
	if id == 0 {
		id = generationID.Add(1)
	}
	d.EnableBridgePaddles(false)
	d.menu.watch.Store(nil)
	d.menu.pending.Store(nil)
	d.menu.active = 0
	h.generation.Store(id)
	h.mapped = mapped
	h.serial, h.count = 0, 0
}

func (h *reportHistory) publish(generation uint32, p padReport) {
	h.mu.Lock()
	defer h.mu.Unlock()
	if generation == 0 || generation != h.generation.Load() {
		return
	}
	completedWrites.Add(1)
	// Ignore repeated states and sensor-only updates. The final held / released
	// state is complete even if an abnormally slow observer overruns the ring.
	if h.count > 0 && h.frames[(h.serial-1)%reportCount] == p {
		return
	}
	h.frames[h.serial%reportCount] = p
	h.serial++
	if h.count < reportCount {
		h.count++
	}
}

// ReadOutput copies reports newer than the caller's generation:serial cursor.
// A zero cursor requests only the current state, e.g. returning to the editor.
// Each reader has its own cursor, and an idle frame still describes held buttons.
func (d *Device) ReadOutput(dst []byte, cursor uint64) int {
	if len(dst) < OutputBufferSize || d.IsClosed() {
		return 0
	}
	h := &d.reports
	h.mu.Lock()
	defer h.mu.Unlock()
	if h.count == 0 || d.IsClosed() {
		return 0
	}
	id := h.generation.Load()
	flags := byte(0)
	if h.mapped {
		flags = 1
	}
	n := 1
	if cursor != 0 {
		n = h.count
		if id == uint32(cursor>>32) {
			distance := h.serial - uint32(cursor)
			if distance > uint32(n) {
				flags |= 2
			} else {
				n = max(1, int(distance))
			}
		}
	}
	for i := 0; i < n; i++ {
		seq := h.serial - uint32(n-1-i)
		p := h.frames[(seq-1)%reportCount]
		b := dst[i*reportSize:][:reportSize]
		p.encode(b, id, seq, flags)
	}
	return n * reportSize
}

func (p padReport) encode(b []byte, id, seq uint32, flags byte) {
	b[0], b[1], b[2], b[3] = 1, p.model, flags, 0
	binary.LittleEndian.PutUint32(b[4:], id)
	binary.LittleEndian.PutUint32(b[8:], seq)
	binary.LittleEndian.PutUint32(b[12:], p.keys)
	for j, v := range p.axes {
		binary.LittleEndian.PutUint16(b[16+2*j:], uint16(v))
	}
}

// EncodeOutput gives the isolated mapped-output helper the exact same
// report format. Only its standalone controller can call this after a write.
func EncodeOutput(kind Type, data []byte, id, seq uint32) (b [reportSize]byte, ok bool) {
	if p, valid := decodeReport(kind, data); valid && id != 0 {
		p.encode(b[:], id, seq, 1)
		return b, true
	}
	return b, false
}

// Bit positions 0..17 follow the Studio SDL-order row, followed by two
// paddles, two function buttons, mute, touch contacts 1/2, and Switch C.
func buttonBits(state uint32, masks ...uint32) (v uint32) {
	for i, m := range masks {
		if state&m != 0 {
			v |= 1 << i
		}
	}
	return v
}
func (p *padReport) set(bit uint, down bool) {
	if down {
		p.keys |= 1 << bit
	}
}
func (p *padReport) sony(buttons uint32, dpad, lt, rt uint8, lx, ly, rx, ry int8, finger1, finger2 bool) {
	// DS4 and DualSense share the face, shoulder, menu and stick click masks.
	p.keys = buttonBits(buttons, dualsense.ButtonCross, dualsense.ButtonCircle, dualsense.ButtonSquare, dualsense.ButtonTriangle,
		dualsense.ButtonCreate, 0, dualsense.ButtonOptions, dualsense.ButtonL3, dualsense.ButtonR3, dualsense.ButtonL1, dualsense.ButtonR1)
	p.keys |= buttonBits(uint32(dpad), dualsense.DPadUp, dualsense.DPadDown, dualsense.DPadLeft, dualsense.DPadRight) << 11
	p.set(15, lt != 0 || buttons&dualsense.ButtonL2 != 0)
	p.set(16, rt != 0 || buttons&dualsense.ButtonR2 != 0)
	p.set(23, finger1)
	p.set(24, finger2)
	p.axes = [4]int16{int16(lx) * 256, int16(ly) * 256, int16(rx) * 256, int16(ry) * 256}
}
func invertY(v int16) int16 {
	if v == -32768 {
		return 32767
	}
	return -v
}
func switchAxis(v uint16) int16 { return int16((int32(min(v, 4095)) - int32(ns2pro.StickCenter)) * 16) }

func decodeReport(kind Type, b []byte) (p padReport, ok bool) {
	switch kind {
	case DeviceTypeXbox360:
		var s xbox360.InputState
		if s.UnmarshalBinary(b) != nil {
			return p, false
		}
		p.model = 1
		p.keys = buttonBits(s.Buttons, xbox360.ButtonA, xbox360.ButtonB, xbox360.ButtonX, xbox360.ButtonY,
			xbox360.ButtonBack, xbox360.ButtonGuide, xbox360.ButtonStart, xbox360.ButtonLThumb, xbox360.ButtonRThumb,
			xbox360.ButtonLShoulder, xbox360.ButtonRShoulder, xbox360.ButtonDPadUp, xbox360.ButtonDPadDown, xbox360.ButtonDPadLeft, xbox360.ButtonDPadRight)
		p.set(15, s.LT != 0)
		p.set(16, s.RT != 0)
		p.axes = [4]int16{s.LX, invertY(s.LY), s.RX, invertY(s.RY)}
	case DeviceTypeDualShock4:
		var s dualshock4.InputState
		if s.UnmarshalBinary(b) != nil {
			return p, false
		}
		p.model = 2
		p.sony(uint32(s.Buttons), s.DPad, s.L2, s.R2, s.LX, s.LY, s.RX, s.RY, s.Touch1Active, s.Touch2Active)
		p.set(5, s.Buttons&dualshock4.ButtonPS != 0)
		p.set(17, s.Buttons&dualshock4.ButtonTouchpadClick != 0)
	case DeviceTypeDualSense, DeviceTypeDualSenseEdge:
		var s dualsense.InputState
		if s.UnmarshalBinary(b) != nil {
			return p, false
		}
		p.model = 4
		p.sony(s.Buttons, s.DPad, s.L2, s.R2, s.LX, s.LY, s.RX, s.RY, s.Touch1Active, s.Touch2Active)
		p.set(5, s.Buttons&dualsense.ButtonPS != 0)
		p.set(17, s.Buttons&dualsense.ButtonTouchpad != 0)
		p.set(22, s.Buttons&dualsense.ButtonMicMute != 0)
		if kind == DeviceTypeDualSenseEdge {
			p.model = 5
			p.keys |= buttonBits(s.Buttons, dualsense.ButtonEdgeL4, dualsense.ButtonEdgeR4, dualsense.ButtonEdgeLFn, dualsense.ButtonEdgeRFn) << 18
		}
	case DeviceTypeNS1Pro, DeviceTypeNS2Pro:
		var s ns2pro.InputState
		if s.UnmarshalBinary(b) != nil {
			return p, false
		}
		p.model = 6
		p.keys = buttonBits(s.Buttons, ns2pro.ButtonB, ns2pro.ButtonA, ns2pro.ButtonY, ns2pro.ButtonX,
			ns2pro.ButtonMinus, ns2pro.ButtonHome, ns2pro.ButtonPlus, ns2pro.ButtonLeftStick, ns2pro.ButtonRightStick,
			ns2pro.ButtonL, ns2pro.ButtonR, ns2pro.ButtonUp, ns2pro.ButtonDown, ns2pro.ButtonLeft, ns2pro.ButtonRight,
			ns2pro.ButtonZL, ns2pro.ButtonZR, ns2pro.ButtonCapture)
		if kind == DeviceTypeNS2Pro {
			p.model = 3
			p.keys |= buttonBits(s.Buttons, ns2pro.ButtonGL, ns2pro.ButtonGR) << 18
			p.set(25, s.Buttons&ns2pro.ButtonC != 0)
		}
		p.axes = [4]int16{switchAxis(s.LX), invertY(switchAxis(s.LY)), switchAxis(s.RX), invertY(switchAxis(s.RY))}
	default:
		return p, false
	}
	return p, true
}
