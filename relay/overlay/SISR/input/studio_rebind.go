//go:build studio

package input

import (
	"fmt"
	"log/slog"
	"os"
	"slices"
	"time"

	"github.com/Alia5/SISR/sdl"
)

// Steam may move the physical controller's mapping to a new XInput slot before
// SDL sends the old slot's removal. Never select an arbitrary second controller.
type SteamPair struct {
	owner      *Device
	retry      time.Time
	nextScan   time.Time
	nextXInput time.Time
	xinputStep int
	lastScan   string
}

// SDL's Windows HID discovery window class is shared by StudioPads and
// SDL3. If the other DLL receives a hotplug notification this copy may
// never see a changed discovery count. UpdateGamepads alone then returns
// stale IDs. In our pinned SDL, SDL_HIDAPIDriverHintChanged invalidates
// the count and retries opening previously unavailable devices. Both
// spellings mean enabled, so no active HID driver is disabled or restarted.
func (p *SteamPair) rescanDue(now time.Time) bool {
	if now.Before(p.nextScan) {
		return false
	}
	p.nextScan = now.Add(1500 * time.Millisecond)
	return true
}

func (p *SteamPair) xinputRescanDue(now time.Time) bool {
	if p.nextXInput.IsZero() {
		p.nextXInput = now.Add(600 * time.Millisecond)
		p.xinputStep = 1
		return false
	}
	if now.Before(p.nextXInput) {
		return false
	}
	switch p.xinputStep {
	case 1:
		p.nextXInput = now.Add(1200 * time.Millisecond)
		p.xinputStep = 2
	default:
		p.nextXInput = now.Add(2500 * time.Millisecond)
	}
	return true
}

// A missing, failed or inconclusive capability probe falls back to the
// previous recovery path. This check never selects an input source.
func (p *SteamPair) restartDue(now time.Time, empty, unpaired, motionLive bool, absent func() bool) bool {
	if (!empty && !unpaired) || !p.xinputRescanDue(now) {
		return false
	}
	return empty || !motionLive || !absent()
}

// SDL3 clears its Steam slot table on joystick shutdown without resetting its
// static SteamVirtualGamepadInfo mtime cache. Advance the file mtime so the
// next InitSubSystem reloads [slot 0/1] alongside XINPUT_JoystickDetect().
func BumpSteamVirtualGamepadInfo(now time.Time) {
	path := os.Getenv("SteamVirtualGamepadInfo")
	if path == "" {
		return
	}
	t := now
	if info, err := os.Stat(path); err == nil && !t.After(info.ModTime()) {
		t = info.ModTime().Add(time.Second)
	}
	_ = os.Chtimes(path, t, t)
}

func (ds *deviceStore) hasUnpairedPhysical() bool {
	hasPhysical, hasPaired := false, false
	for _, d := range ds.Devices() {
		if d == nil {
			continue
		}
		d.Lock()
		if d.RealGamepad != nil {
			hasPhysical = true
			if d.SteamVirtualGamepad != nil {
				hasPaired = true
			}
		}
		d.Unlock()
	}
	return hasPhysical && !hasPaired
}

func refreshHID(current string, write func(sdl.Hint, string) error) error {
	next := "true"
	if current == "true" {
		next = "1"
	}
	return write(sdl.HintJoystickHIDAPI, next)
}

func (p *SteamPair) reportScan(ds *deviceStore, ids []sdl.GamepadID, err error) {
	// Avoid logging persistent HID paths, controller serials and raw input.
	state := fmt.Sprintf("count=%d hint_ok=%t", len(ids), err == nil)
	for _, id := range ids {
		kind := "ignored"
		if d, ok := ds.DeviceForID(id); ok {
			if d.SteamVirtualGamepad != nil {
				kind = "paired"
			} else {
				kind = "physical"
			}
		} else if path := sdl.GetGamepadPathForID(id); path != "" && ds.checkSource(path) {
			kind = "physical-not-open"
		}
		state += fmt.Sprintf(" %d:%04x/%04x=%s", id, sdl.GetGamepadVendorForID(id), sdl.GetGamepadProductForID(id), kind)
	}
	if state != p.lastScan {
		p.lastScan = state
		slog.Info("Studio SDL recovery scan", "state", state)
	}
}

// Poll is called only from the SDL event thread. The store lock always precedes the device lock.
func (p *SteamPair) Poll(store DeviceStore, owner *Device, now time.Time, motionLive bool) {
	if p.owner != owner {
		*p = SteamPair{owner: owner}
	}
	if now.Before(p.retry) {
		return
	}
	p.retry = now.Add(200 * time.Millisecond)
	ds, ok := store.(*deviceStore)
	if !ok || ds.checkSource == nil {
		return
	}
	if owner != nil {
		owner.Lock()
		live := owner.CheckOutputSource()
		owner.Unlock()
		if live {
			return
		}
	} else {
		p.retry = now.Add(200 * time.Millisecond)
	}
	// Steam can replace both the slot and the handle without a corresponding
	// SDL Added event. Re-read the complete set, including already open IDs.
	rescan := p.rescanDue(now)
	var hintErr error
	if rescan && sdl.GetHintBoolean(sdl.HintJoystickHIDAPI, true) {
		hintErr = refreshHID(sdl.GetHint(sdl.HintJoystickHIDAPI), sdl.SetHint)
	}
	sdl.UpdateGamepads()
	ids, err := sdl.GetGamepads()
	if err != nil {
		return
	}
	ds.reconcile(ids, now)
	// A mapped slot can enumerate before its physical counterpart. Retry
	// skipped IDs once after all real devices have had a chance to register.
	var skipped []sdl.GamepadID
	for _, id := range ids {
		if _, exists := ds.DeviceForID(id); exists {
			continue
		}
		if d, _ := ds.OpenGamePad(id); d == nil {
			skipped = append(skipped, id)
		}
	}
	for _, id := range skipped {
		_, _ = ds.OpenGamePad(id)
	}
	// A keyboard-only layout can remain unpaired indefinitely. Do not
	// tear down an active sensor stream to look for an absent XInput
	// slot. Normal SDL discovery and Steam handle checks above still run.
	if p.restartDue(now, ds.Empty(), ds.hasUnpairedPhysical(), motionLive, noXInputSlots) {
		ds.quit()
		sdl.QuitSubSystem(sdl.InitFlagGamepad | sdl.InitFlagJoystick)
		BumpSteamVirtualGamepadInfo(now)
		if initErr := sdl.InitSubSystem(sdl.InitFlagGamepad | sdl.InitFlagJoystick); initErr != nil {
			slog.Warn("Studio SDL XInput rescan init failed", "error", initErr)
		} else {
			sdl.UpdateGamepads()
			if freshIDs, freshErr := sdl.GetGamepads(); freshErr == nil {
				ids = freshIDs
				var retrySkipped []sdl.GamepadID
				for _, id := range ids {
					if d, _ := ds.OpenGamePad(id); d == nil {
						retrySkipped = append(retrySkipped, id)
					}
				}
				for _, id := range retrySkipped {
					_, _ = ds.OpenGamePad(id)
				}
				slog.Info("Studio SDL XInput + SteamVirtualGamepadInfo rescan", "count", len(ids))
			}
		}
	}
	if rescan {
		p.reportScan(ds, ids, hintErr)
	}
}

// Never change the handle of a live pair. Once disconnected, remove its
// stale slot before considering a new one. An independent slot still has
// to pass candidate's unique-physical-model check and nonzero Steam handle.
func (ds *deviceStore) reconcile(ids []sdl.GamepadID, now time.Time) {
	ds.mtx.Lock()
	defer ds.mtx.Unlock()
	seen := make(map[*Device]bool)
	for _, d := range ds.devices {
		if d == nil || seen[d] {
			continue
		}
		seen[d] = true
		d.Lock()
		if d.CheckOutputSource() {
			d.Unlock()
			continue
		}
		real, old := d.RealGamepad, d.SteamVirtualGamepad
		valid := real != nil && eligible(real) && slices.Contains(ids, real.ID())
		for id, registered := range ds.devices {
			if registered == d && (!valid || id != real.ID()) {
				delete(ds.devices, id)
			}
		}
		if !valid {
			d.Close()
			d.Unlock()
			continue
		}
		if old != nil && old != real {
			old.Close()
		}
		d.SteamVirtualGamepad = nil
		// Only a fresh physical proof can retire a cached Steam handle.
		// The gamepad seen by SDL must still have the same path and model.
		if d.source.revalidate(now, real.Path(), model(real)) {
			if handle := real.GetSteamHandle(); handle != 0 {
				d.source.handle = handle
				d.SteamVirtualGamepad = real
				slog.Info("Steam mapping recovered on verified physical interface", "id", real.ID())
			}
		}
		d.Unlock()
	}
	ds.deviceIdxOrder = slices.DeleteFunc(ds.deviceIdxOrder, func(id sdl.GamepadID) bool {
		return ds.devices[id] == nil
	})
}

func (b *sourceBinding) revalidate(now time.Time, path string, id modelID) bool {
	if b.active || b.path != path || !b.model.matches(id) || !b.physical(now) {
		return false
	}
	b.handle = 0
	return true
}
