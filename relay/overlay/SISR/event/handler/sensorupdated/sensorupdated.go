package sensorupdated

import (
	"context"
	"encoding"
	"log/slog"
	"math"
	"time"

	"github.com/Alia5/SISR/cmd"
	"github.com/Alia5/SISR/event/handler"
	"github.com/Alia5/SISR/input/viiperdevice"
	"github.com/Alia5/SISR/sdl"
	"github.com/Alia5/VIIPER/device/ns2pro"
)

func SensorUpdated(c *cmd.SISRContext) handler.Operation[sdl.Event] {
	return handler.Operation[sdl.Event]{
		Event:   sdl.EventTypeGamepadSensorUpdate,
		Handler: handler.HandleFunc(sensorUpdate(c)),
	}
}

func sensorUpdate(c *cmd.SISRContext) func(ctx context.Context, input sdl.Event) error {

	c.Config.Lock()
	immediateSensorUpdates := c.Config.ImmediateSensorUpdates
	c.Config.Unlock()

	return func(ctx context.Context, input sdl.Event) error {
		var ev, other *sdl.GamepadSensorEvent
		switch e := input.(type) {
		case *sdl.GamepadSensorEvent:
			ev = e
		case *sensorPair:
			ev, other = e.GamepadSensorEvent, e.second
		default:
			return nil
		}
		gpID := sdl.GamepadID(ev.Which)
		dev, ok := c.DeviceStore.DeviceForID(gpID)
		if !ok {
			return nil
		}
		dev.Lock()
		defer dev.Unlock()

		if dev.RealGamepad == nil || dev.RealGamepad.ID() != gpID {
			return nil
		}

		pad := dev.ViiperDevice
		motionOnly := pad == nil
		if motionOnly {
			pad = c.MotionOnly.Target(dev)
			if pad == nil {
				return nil
			}
		} else if dev.SteamVirtualGamepad == nil {
			return nil
		} else if pad.IsClosed() {
			slog.Info("VIIPER device is closed, cleaning up...", "id", gpID)
			dev.ViiperDevice = nil
			return nil
		}

		updated := applySensor(pad, ev)
		if other != nil {
			updated = applySensor(pad, other) || updated
		}

		// Without an XInput slot no gamepad event can flush a sensor pair.
		if updated && (immediateSensorUpdates || motionOnly) {
			pad.QueueStateSend()
			if motionOnly {
				c.MotionOnly.Published(time.Now())
			}
		}

		return nil
	}
}

// Forward the same axes as the physical Gordon monitor, in SDL units.
func GordonMotion(dev *viiperdevice.Device, raw [6]int16) bool {
	const g = 9.80665 / 16384
	const rad = (2000.0 / 32768) * (math.Pi / 180)
	a := sdl.GamepadSensorEvent{Sensor: int32(sdl.SensorTypeAccelerometer),
		Data0: float32(raw[0]) * g, Data1: float32(raw[2]) * g, Data2: -float32(raw[1]) * g}
	r := sdl.GamepadSensorEvent{Sensor: int32(sdl.SensorTypeGyroscope),
		Data0: float32(raw[3]) * rad, Data1: float32(raw[5]) * rad, Data2: float32(raw[4]) * rad}
	return applySensor(dev, &a) && applySensor(dev, &r)
}

func applySensor(dev *viiperdevice.Device, ev *sdl.GamepadSensorEvent) bool {
	sensor := sdl.SensorType(ev.Sensor)
	if sensor != sdl.SensorTypeGyroscope && sensor != sdl.SensorTypeAccelerometer {
		return false
	}
	data := [3]float32{ev.Data0, ev.Data1, ev.Data2}
	switch kind := dev.Type(); kind {
	case viiperdevice.DeviceTypeXbox360:
		return false
	case viiperdevice.DeviceTypeDualShock4:
		updateSensorStateDS4(sensor, data, dev.State())
	case viiperdevice.DeviceTypeDualSense, viiperdevice.DeviceTypeDualSenseEdge:
		updateSensorStateDualSense(sensor, data, dev.State())
	case viiperdevice.DeviceTypeNS1Pro, viiperdevice.DeviceTypeNS2Pro:
		return updateSwitchMotion(kind, sensor, data, dev.State())
	default:
		slog.Warn("Sensors: Cant update unknown VIIPER device type", "device_type", kind)
		return false
	}
	return true
}

// updateSwitchMotion converts the SDL event into the axes on the wire.
// Both models use ns2pro.InputState, but their USB axis conventions differ.
// SDL_hidapi_switch.c decodes (-Y,Z,-X), SDL_hidapi_switch2.c (X,Z,-Y).
func updateSwitchMotion(kind viiperdevice.Type, sensor sdl.SensorType, data [3]float32, state *encoding.BinaryMarshaler) bool {
	if sensor != sdl.SensorTypeGyroscope && sensor != sdl.SensorTypeAccelerometer {
		return false
	}
	for _, v := range data {
		if math.IsNaN(float64(v)) || math.IsInf(float64(v), 0) {
			return false
		}
	}
	const gravity = 9.80665
	x, y, z := data[0], data[1], data[2]
	var axes [3]float32
	var perDegree float64
	switch kind {
	case viiperdevice.DeviceTypeNS1Pro:
		axes = [3]float32{-z, -x, y}
		// The factory SPI record (0x6020) reports 0x343b counts per 936 deg/s.
		perDegree = 0x343b / 936.0
	case viiperdevice.DeviceTypeNS2Pro:
		axes = [3]float32{x, -z, y}
		perDegree = 16.384
	default:
		return false
	}
	scale := 4096.0 / gravity
	if sensor == sdl.SensorTypeGyroscope {
		scale = (180 / math.Pi) * perDegree
	}
	var raw [3]int16
	for i, v := range axes {
		raw[i] = int16(math.Round(max(float64(math.MinInt16), min(float64(math.MaxInt16), float64(v)*scale))))
	}
	s, ok := (*state).(*ns2pro.InputState)
	if !ok || s == nil {
		s = ns2pro.NewInputState()
		*state = s
	}
	if sensor == sdl.SensorTypeGyroscope {
		s.GyroX, s.GyroY, s.GyroZ = raw[0], raw[1], raw[2]
	} else {
		s.AccelX, s.AccelY, s.AccelZ = raw[0], raw[1], raw[2]
	}
	return true
}
