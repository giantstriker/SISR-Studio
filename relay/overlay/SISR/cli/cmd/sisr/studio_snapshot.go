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

// SDL owns all gamepad handles. Readers only touch immutable, serialized state.
func refreshStudioState(c *cmd.SISRContext) {
	if !requested.Swap(false) {
		return
	}
	data, err := json.Marshal(struct {
		Version string
		Devices devices.DeviceInfo
	}{meta.Version, devices.Snapshot(c)})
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
