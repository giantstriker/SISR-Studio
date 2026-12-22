//go:build studio

package input

import (
	"context"
	"strings"
	"time"

	"github.com/Alia5/SISR/sdl"
)

// Session-scoped verifier supplied by the Rust host. An unconfigured store cannot
// promote an SDL device to a physical input, even when it has a Steam handle.
type sourceKey struct{}

func WithSourceCheck(ctx context.Context, check func(string) bool) context.Context {
	return context.WithValue(ctx, sourceKey{}, check)
}

func SourceCheck(ctx context.Context) func(string) bool {
	if ctx == nil {
		return nil
	}
	check, _ := ctx.Value(sourceKey{}).(func(string) bool)
	return check
}

type modelID struct{ vendor, product uint16 }

func model(gp *sdl.Gamepad) modelID {
	return modelID{gp.Vendor(), gp.Product()}
}

func (id modelID) valid() bool { return id.vendor != 0 && id.product != 0 }
func (id modelID) matches(other modelID) bool {
	return id.valid() && id == other
}

func eligible(gp *sdl.Gamepad) bool {
	return gp.Connected() && !sdl.IsJoystickVirtual(sdl.JoystickID(gp.ID())) &&
		!studioOutput(gp.Name(), gp.Serial())
}

var serialSeparators = strings.NewReplacer(":", "", "-", "")

func studioOutput(name, serial string) bool {
	serial = strings.ToLower(strings.TrimSpace(serial))
	if strings.HasPrefix(serial, "viiper-ns2pro-") {
		return true
	}
	// SDL can use the HID serial, the pairing MAC, or the little-endian
	// bytes of that MAC. Reject all representations before source pairing.
	switch serialSeparators.Replace(serial) {
	case "1111020bf619a500", "020bf619a500", "viiperns2pro", "296013f",
		"e55700gtd1190a500", "e55701gtd1190a500", "e55e00gtd1190a500", "e55e01gtd1190a500",
		"a5fa9ccf9200", "0092cf9cfaa5", "a5fe9ccf9200", "0092cf9cfea5",
		"dsa5fa9ccf9200", "dsea5fe9ccf9200":
		return true
	}
	name = strings.ToLower(name)
	return strings.HasPrefix(name, "studio virtual ") || strings.HasPrefix(name, "viiper ")
}

type sourceBinding struct {
	path       string
	model      modelID
	handle     uint64
	check      func(string) bool
	verified   bool
	next       time.Time
	generation uint64
	active     bool
}

func (b *sourceBinding) physical(now time.Time) bool {
	if b.check == nil || b.path == "" {
		return false
	}
	// Registry traversal is bounded independently of report frequency.
	if !now.Before(b.next) {
		b.verified = b.check(b.path)
		b.next = now.Add(500 * time.Millisecond)
	}
	return b.verified
}

func (b *sourceBinding) allows(id modelID, handle uint64) bool {
	return b.model.matches(id) && handle != 0 && (b.handle == 0 || b.handle == handle)
}

func (b *sourceBinding) ready(now time.Time, connected bool, id modelID, handle uint64) bool {
	return connected && b.handle != 0 && b.allows(id, handle) && b.physical(now)
}

// On the SDL thread, with the device locked. Check both live endpoints on
// every update, including when the Steam handle changes without unplugging.
func (d *Device) CheckOutputSource() bool {
	r, m := d.RealGamepad, d.SteamVirtualGamepad
	b := &d.source
	ok := r != nil && m != nil && b.ready(time.Now(),
		r.Connected() && m.Connected() && (r == m || r.GetSteamHandle() == 0), model(m), m.GetSteamHandle())
	if !ok {
		if b.active {
			b.generation++
		}
		if d.ViiperDevice != nil {
			_ = d.ViiperDevice.Close()
			d.ViiperDevice = nil
		}
	}
	b.active = ok
	return ok
}

// Async attach must still belong to the same uninterrupted authorization.
func (d *Device) SourceGeneration() uint64 { return d.source.generation }
func (d *Device) AcceptsAttach(real, mapped *sdl.Gamepad, generation uint64) bool {
	return d.source.active && real != nil && mapped != nil && d.RealGamepad == real &&
		d.SteamVirtualGamepad == mapped && d.source.generation == generation
}

// A Steam slot must correspond to exactly one eligible physical source.
// SDL exposes Steam's VID/PID here, not the emulated XInput slot's VID/PID.
func (ds *deviceStore) candidate(id modelID, handle uint64) *Device {
	var match *Device
	for _, index := range ds.deviceIdxOrder {
		d := ds.devices[index]
		if d == nil || d.RealGamepad == nil || d.RealGamepad.ID() != index ||
			!d.RealGamepad.Connected() || !d.source.model.matches(id) {
			continue
		}
		if match != nil {
			return nil
		}
		match = d
	}
	if match == nil || match.SteamVirtualGamepad != nil || !match.source.allows(id, handle) ||
		!match.source.physical(time.Now()) {
		return nil
	}
	return match
}
