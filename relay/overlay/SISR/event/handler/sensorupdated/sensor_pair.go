package sensorupdated

import (
	"context"

	"github.com/Alia5/SISR/sdl"
)

// SDL reports one DS4 sample as two consecutive events. Keep both updates
// under the device lock and publish only the complete six-axis state.
type sensorPair struct {
	*sdl.GamepadSensorEvent
	second *sdl.GamepadSensorEvent
}

func complementary(a, b *sdl.GamepadSensorEvent) bool {
	if a.Which != b.Which || a.Timestamp != b.Timestamp || a.SensorTimestamp != b.SensorTimestamp ||
		(a.Timestamp == 0 && a.SensorTimestamp == 0) {
		return false
	}
	x, y := sdl.SensorType(a.Sensor), sdl.SensorType(b.Sensor)
	return x == sdl.SensorTypeGyroscope && y == sdl.SensorTypeAccelerometer ||
		x == sdl.SensorTypeAccelerometer && y == sdl.SensorTypeGyroscope
}

// DrainEvents only looks at the next already queued SDL event. It never
// waits for an absent companion, reorders other input, or holds a sample
// over a poll boundary (including disconnect / output changes).
func DrainEvents(ctx context.Context, ev sdl.Event, poll func() (sdl.Event, bool), route func(context.Context, sdl.Event)) {
	for ev != nil && ctx.Err() == nil {
		if a, ok := ev.(*sdl.GamepadSensorEvent); ok {
			next, _ := poll()
			if b, ok := next.(*sdl.GamepadSensorEvent); ok && complementary(a, b) {
				ev = &sensorPair{a, b}
			} else {
				route(ctx, ev)
				ev = next
				continue
			}
		}
		route(ctx, ev)
		if ctx.Err() != nil {
			return
		}
		ev, _ = poll()
	}
}
