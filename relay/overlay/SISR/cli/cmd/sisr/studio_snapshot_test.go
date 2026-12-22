package sisr

import (
	"encoding/json"
	"github.com/Alia5/SISR/cmd"
	"github.com/Alia5/SISR/input"
	"testing"
	"time"
)

func TestStudioSnapshot(t *testing.T) {
	studioState.Store(nil)
	requested.Store(false)
	defer func() { studioState.Store(nil); requested.Store(false) }()
	store, closeStore, err := input.NewDeviceStore(false, false)
	if err != nil {
		t.Fatal(err)
	}
	defer closeStore()
	c := &cmd.SISRContext{DeviceStore: store}
	out := make(chan []byte, 1)
	go func() { out <- StudioSnapshot() }()
	limit := time.Now().Add(time.Second)
	for !requested.Load() && time.Now().Before(limit) {
		time.Sleep(time.Millisecond)
	}
	refreshStudioState(c)
	var result struct {
		Version string
		Devices []any
	}
	if err := json.Unmarshal(<-out, &result); err != nil || result.Devices == nil || len(result.Devices) != 0 {
		t.Fatalf("bad snapshot: %v %v", result, err)
	}
	studioState.Store(nil)
	if data := StudioSnapshot(); data != nil {
		t.Fatal("stale state after shutdown")
	}
}
