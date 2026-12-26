package sisr

import (
	"encoding/json"
	"sync/atomic"
	"time"

	"github.com/Alia5/SISR/api/handler/devices"
	"github.com/Alia5/SISR/cmd"
	"github.com/Alia5/SISR/meta"
)

type snapshot struct {
	at   time.Time
	data []byte
}

var studioState atomic.Pointer[snapshot]
var requested atomic.Bool

// The USB connection survives a lost source. Neither the requested model
// nor the presence of SDL pairs proves that a USB controller is online.
func (o *outputSession) usbModel() string {
	if o != nil && o.output != nil && o.output.Pad != nil && !o.output.Pad.IsClosed() {
		return string(o.output.Pad.Type())
	}
	return ""
}

// SDL owns all gamepad handles. Readers only touch immutable, serialized state.
func refreshStudioState(c *cmd.SISRContext, o *outputSession) {
	if !requested.Swap(false) {
		return
	}
	data, err := json.Marshal(struct {
		Version  string
		Devices  devices.DeviceInfo
		USBModel string
	}{meta.Version, devices.Snapshot(c), o.usbModel()})
	if err == nil {
		studioState.Store(&snapshot{time.Now(), data})
	}
}

func StudioSnapshot() []byte {
	requested.Store(true)
	deadline := time.Now().Add(200 * time.Millisecond)
	for {
		state := studioState.Load()
		if state != nil && time.Since(state.at) < 250*time.Millisecond {
			return state.data
		}
		if time.Now().After(deadline) {
			return nil
		}
		time.Sleep(2 * time.Millisecond)
	}
}
