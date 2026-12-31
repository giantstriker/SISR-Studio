//go:build studio

package input

import (
	"context"
	"strings"
	"time"

	"github.com/Alia5/SISR/sdl"
	"github.com/Alia5/VIIPER/device"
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
func steamVirtualModel(id modelID) bool {
	return (id.vendor == 0x045E && id.product == 0x028E) || (id.vendor == 0x28DE && id.product == 0x11FF)
}

func privateXbox(id modelID, revision uint16) bool {
	return id == (modelID{0x045e, 0x028e}) && revision == device.StudioRelayXboxVersion
}

func eligible(gp *sdl.Gamepad) bool {
	return gp.Connected() && !sdl.IsJoystickVirtual(sdl.JoystickID(gp.ID())) &&
		!studioOutput(gp.Name(), gp.Serial())
}

var serialSeparators = strings.NewReplacer(":", "", "-", "")

func isGihSourceSerial(serial string) bool {
	clean := serialSeparators.Replace(strings.ToLower(strings.TrimSpace(serial)))
	return strings.Contains(clean, "c1ea054cd4a1") ||
		strings.Contains(clean, "a1d44c05eac1") ||
		strings.Contains(clean, "gihsrcds4")
}

func isAsciiHex(b byte) bool {
	return (b >= '0' && b <= '9') || (b >= 'a' && b <= 'f')
}

func has0xSuffix(s, prefix string) bool {
	if !strings.HasPrefix(s, prefix) {
		return false
	}
	tail := s[len(prefix):]
	return len(tail) == 2 && tail[0] == '0' && isAsciiHex(tail[1])
}

func has0xPrefix(s, suffix string) bool {
	if !strings.HasSuffix(s, suffix) {
		return false
	}
	head := s[:len(s)-len(suffix)]
	return len(head) == 2 && head[0] == '0' && isAsciiHex(head[1])
}

func studioOutput(name, serial string) bool {
	if isGihSourceSerial(serial) {
		return false
	}
	serial = strings.ToLower(strings.TrimSpace(serial))
	cleanSerial := serialSeparators.Replace(serial)
	if strings.HasPrefix(serial, "viiper-ns2pro-") || strings.HasPrefix(serial, "viiper-ns1pro-") {
		return true
	}
	// SDL can use the HID serial, the pairing MAC, or the little-endian
	// bytes of that MAC (with VIIPER 00..0f multi-session suffixes).
	switch cleanSerial {
	case "viiperns2pro", "viiperns1pro", "viiperns1pro01", "296013f", "45e28e9e782ab":
		return true
	}
	for _, prefix := range []string{
		"1111020bf619a5", "020bf619a5",
		"e55700gtd1190a5", "e55701gtd1190a5",
		"e55e00gtd1190a5", "e55e01gtd1190a5",
		"a5fa9ccf92", "a5fe9ccf92",
		"dsa5fa9ccf92", "dsea5fe9ccf92",
	} {
		if has0xSuffix(cleanSerial, prefix) {
			return true
		}
	}
	if has0xPrefix(cleanSerial, "92cf9cfaa5") || has0xPrefix(cleanSerial, "92cf9cfea5") {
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
	gihSource  bool
	xboxRelay  bool
	verified   bool
	next       time.Time
	generation uint64
	active     bool
}

// The Steam Input slot carries Gordon's original VID/PID, not the
// receiver HID path. Authorize only that mapped slot, never generic XInput.
func (id modelID) gordon() bool {
	return id.vendor == 0x28de && (id.product == 0x1102 || id.product == 0x1142)
}

func (b *sourceBinding) physical(now time.Time) bool {
	if b.check == nil {
		return false
	}
	if b.model.gordon() {
		return b.handle != 0 && b.check("Studio/Gordon")
	}
	if b.xboxRelay {
		// Windows' XInput index is not Steam's player index. Rust independently
		// verifies the live USB/IP instance before this endpoint can be used.
		if !now.Before(b.next) {
			b.verified = b.check("Studio/XboxRelay")
			b.next = now.Add(250 * time.Millisecond)
		}
		return b.verified
	}
	if b.gihSource {
		return true
	}
	// On Windows, physical Xbox/XInput controllers may report an empty SDL path.
	// Consult the host XInput slot verifier so HidHide-only bridge mode rejects raw XInput slots.
	if b.path == "" {
		if !b.model.valid() {
			return false
		}
		if !now.Before(b.next) {
			b.verified = b.check("XInput#0")
			b.next = now.Add(500 * time.Millisecond)
		}
		return b.verified
	}
	// Registry traversal is bounded independently of report frequency.
	if !now.Before(b.next) {
		b.verified = b.check(b.path)
		b.next = now.Add(500 * time.Millisecond)
	}
	return b.verified
}

func (b *sourceBinding) allows(id modelID, handle uint64) bool {
	if b.model.gordon() || id.gordon() {
		return b.model.gordon() && id.gordon() && handle != 0 && b.handle == handle
	}
	return (b.model.matches(id) || steamVirtualModel(id)) && handle != 0 && (b.handle == 0 || b.handle == handle)
}

func (b *sourceBinding) ready(now time.Time, connected bool, id modelID, handle uint64) bool {
	return connected && b.handle != 0 && b.allows(id, handle) && b.physical(now)
}

// On the SDL thread, with the device locked. Check both live endpoints on
// every update, including when the Steam handle changes without unplugging.
func (d *Device) CheckOutputSource() bool {
	r, m := d.RealGamepad, d.SteamVirtualGamepad
	if r != nil && m == nil && r.GetSteamHandle() != 0 {
		d.SteamVirtualGamepad = r
		d.source.handle = r.GetSteamHandle()
		m = r
	}
	b := &d.source
	ok := r != nil && m != nil && b.ready(time.Now(),
		r.Connected() && m.Connected() && (r == m || r.GetSteamHandle() == 0), model(m), m.GetSteamHandle())
	if !ok {
		if b.active {
			b.generation++
			b.next = time.Time{}
		}
		d.detachOutput()
	}
	b.active = ok
	return ok
}

// On the SDL thread. A lost Steam slot alone may need the host layout
// reasserted. A disconnected or unverified physical device never does.
func (d *Device) PhysicalOnline(now time.Time) bool {
	d.Lock()
	defer d.Unlock()
	return d.RealGamepad != nil && d.source.physical(now) && d.RealGamepad.Connected()
}

// Async attach must still belong to the same uninterrupted authorization.
func (d *Device) GordonMapped() bool {
	return d.source.active && d.source.model.gordon() && d.source.handle != 0
}

func (d *Device) SourceGeneration() uint64 { return d.source.generation }
func (d *Device) AcceptsAttach(real, mapped *sdl.Gamepad, generation uint64) bool {
	return d.source.active && real != nil && mapped != nil && d.RealGamepad == real &&
		d.SteamVirtualGamepad == mapped && d.source.generation == generation
}

// A Steam slot must correspond to exactly one eligible physical source.
// SDL exposes Steam's VID/PID here, or an emulated XInput/Steam Virtual Gamepad VID/PID.
func (ds *deviceStore) candidate(id modelID, handle uint64) *Device {
	var exact, fallback *Device
	exactCount, fallbackCount := 0, 0
	for _, index := range ds.deviceIdxOrder {
		d := ds.devices[index]
		if d == nil || d.RealGamepad == nil || d.RealGamepad.ID() != index ||
			!d.RealGamepad.Connected() || d.SteamVirtualGamepad != nil {
			continue
		}
		if d.source.model.matches(id) {
			exact = d
			exactCount++
		} else if steamVirtualModel(id) && !d.source.model.gordon() {
			fallback = d
			fallbackCount++
		}
	}
	var match *Device
	if exactCount == 1 {
		match = exact
	} else if exactCount == 0 && fallbackCount == 1 {
		match = fallback
	}
	if match == nil || !match.source.allows(id, handle) || !match.source.physical(time.Now()) {
		return nil
	}
	return match
}
