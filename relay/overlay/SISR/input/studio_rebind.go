//go:build studio

package input

import (
	"log/slog"
	"slices"
	"time"

	"github.com/Alia5/SISR/sdl"
)

// Steam may move the physical controller's mapping to a new XInput slot before
// SDL sends the old slot's removal. Never select an arbitrary second controller.
type SteamPair struct {
	owner *Device
	retry time.Time
}

// Poll is called only from the SDL event thread. The store lock always precedes the device lock.
func (p *SteamPair) Poll(store DeviceStore, owner *Device, now time.Time) {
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
	// On startup the mapped slot can arrive before its physical device.
	if owner == nil {
		// HID permissions and Steam handles can become available after SDL's
		// Added event. Retry through the same verifier, including an empty store.
		p.retry = now.Add(750 * time.Millisecond)
		ids, err := sdl.GetGamepads()
		if err != nil {
			return
		}
		for _, id := range ids {
			d, exists := ds.DeviceForID(id)
			if !exists {
				_, _ = ds.OpenGamePad(id)
				continue
			}
			d.Lock()
			r := d.RealGamepad
			if r != nil && r.ID() == id && d.SteamVirtualGamepad == nil && eligible(r) && d.source.physical(now) {
				if handle := r.GetSteamHandle(); d.source.allows(model(r), handle) {
					d.source.handle = handle
					d.SteamVirtualGamepad = r
				}
			}
			d.Unlock()
		}
		return
	}
	ds.mtx.Lock()
	defer ds.mtx.Unlock()
	owner.Lock()
	defer owner.Unlock()
	old := owner.SteamVirtualGamepad
	if owner.CheckOutputSource() || owner.RealGamepad == nil || owner.RealGamepad == old || !owner.RealGamepad.Connected() || !owner.source.physical(now) {
		return
	}
	handle := owner.source.handle
	if handle == 0 || (old != nil && old.Connected() && old.GetSteamHandle() == handle) {
		return
	}
	ids, err := sdl.GetGamepads()
	if err != nil {
		return
	}
	for _, id := range ids {
		if id == owner.RealGamepad.ID() || (old != nil && id == old.ID()) {
			continue
		}
		if ds.devices[id] != nil {
			continue
		}
		gp, err := sdl.OpenGamepad(id)
		if err != nil {
			continue
		}
		if !eligible(gp) || !owner.source.allows(model(gp), gp.GetSteamHandle()) {
			gp.Close()
			continue
		}
		if old != nil {
			previous := old.ID()
			delete(ds.devices, previous)
			if index := slices.Index(ds.deviceIdxOrder, previous); index >= 0 {
				ds.deviceIdxOrder = slices.Delete(ds.deviceIdxOrder, index, index+1)
			}
			old.Close()
		}
		owner.SteamVirtualGamepad = gp
		ds.devices[id] = owner
		ds.deviceIdxOrder = append(ds.deviceIdxOrder, id)
		slog.Info("Repaired Steam input pairing after slot change", "id", id)
		return
	}
}
