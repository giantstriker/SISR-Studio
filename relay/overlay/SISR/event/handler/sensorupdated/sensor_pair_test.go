package sensorupdated

import (
	"context"
	"slices"
	"testing"

	"github.com/Alia5/SISR/sdl"
)

func motionEvent(kind sdl.SensorType, which uint32, host, sensor uint64) *sdl.GamepadSensorEvent {
	return &sdl.GamepadSensorEvent{
		BaseEvent: sdl.BaseEvent{Type: sdl.EventTypeGamepadSensorUpdate, Timestamp: host},
		Which:     which, Sensor: int32(kind), SensorTimestamp: sensor,
	}
}

func TestSensorBatchPreservesOrderAndBoundaries(t *testing.T) {
	g, a := sdl.SensorTypeGyroscope, sdl.SensorTypeAccelerometer
	x, y := motionEvent(g, 1, 2, 3), motionEvent(a, 1, 2, 3)
	gone := &sdl.GamepadDeviceEvent{BaseEvent: sdl.BaseEvent{Type: sdl.EventTypeGamepadRemoved}}
	for _, tc := range []struct {
		name string
		in   []sdl.Event
		want []int
	}{
		{"gyro first", []sdl.Event{x, y}, []int{2}},
		{"accel first", []sdl.Event{y, x}, []int{2}},
		{"sensor clock only", []sdl.Event{motionEvent(g, 1, 0, 3), motionEvent(a, 1, 0, 3)}, []int{2}},
		{"host clock only", []sdl.Event{motionEvent(g, 1, 2, 0), motionEvent(a, 1, 2, 0)}, []int{2}},
		{"absent sample time", []sdl.Event{motionEvent(g, 1, 0, 0), motionEvent(a, 1, 0, 0)}, []int{1, 1}},
		{"different device", []sdl.Event{x, motionEvent(a, 2, 2, 3)}, []int{1, 1}},
		{"different poll", []sdl.Event{x, motionEvent(a, 1, 3, 3)}, []int{1, 1}},
		{"different sample", []sdl.Event{x, motionEvent(a, 1, 2, 4)}, []int{1, 1}},
		{"no partner", []sdl.Event{x}, []int{1}},
		{"only accel", []sdl.Event{y, y}, []int{1, 1}},
		{"same kind then pair", []sdl.Event{x, x, y}, []int{1, 2}},
		{"disconnect", []sdl.Event{x, gone, y}, []int{1, 1, 1}},
		{"unrelated type", []sdl.Event{x, motionEvent(0, 1, 2, 3), y}, []int{1, 1, 1}},
		{"consecutive", []sdl.Event{x, y, y, x, gone, x, y, x}, []int{2, 2, 1, 2, 1}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			i := 1
			var widths []int
			var replay []sdl.Event
			DrainEvents(context.Background(), tc.in[0], func() (sdl.Event, bool) {
				i++
				if i > len(tc.in) {
					return nil, false
				}
				return tc.in[i-1], true
			}, func(_ context.Context, ev sdl.Event) {
				if pair, ok := ev.(*sensorPair); ok {
					replay = append(replay, pair.GamepadSensorEvent, pair.second)
					widths = append(widths, 2)
				} else {
					replay = append(replay, ev)
					widths = append(widths, 1)
				}
			})
			if !slices.Equal(widths, tc.want) || !slices.Equal(replay, tc.in) || i != len(tc.in)+1 {
				t.Fatalf("batches=%v replay=%v next=%d", widths, replay, i)
			}
		})
	}
}

func TestSensorBatchStopsUnderContinuousInput(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	g := motionEvent(sdl.SensorTypeGyroscope, 1, 3, 4)
	a := motionEvent(sdl.SensorTypeAccelerometer, 1, 3, 4)
	polls, sends := 0, 0
	poll := func() (sdl.Event, bool) {
		polls++
		if polls > 1 {
			t.Fatal("polled after cancellation")
		}
		return a, true
	}
	send := func(context.Context, sdl.Event) { sends++; cancel() }
	DrainEvents(ctx, g, poll, send)
	DrainEvents(ctx, g, poll, send)
	if sends != 1 || polls != 1 {
		t.Fatal(sends, polls)
	}
}
