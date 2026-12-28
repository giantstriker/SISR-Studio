package sensorupdated

import (
	"encoding"
	"math"
	"testing"

	v "github.com/Alia5/SISR/input/viiperdevice"
	"github.com/Alia5/SISR/sdl"
	"github.com/Alia5/VIIPER/device/ns2pro"
)

func TestSwitchMotionAxes(t *testing.T) {
	for _, tc := range []struct {
		kind        v.Type
		accel, gyro [3]int16
	}{
		{v.DeviceTypeNS1Pro, [3]int16{1024, -2048, 4096}, [3]int16{643, -1286, 2571}},
		{v.DeviceTypeNS2Pro, [3]int16{2048, 1024, 4096}, [3]int16{1475, 737, 2949}},
	} {
		t.Run(string(tc.kind), func(t *testing.T) {
			var state encoding.BinaryMarshaler
			const g = 9.80665
			if !updateSwitchMotion(tc.kind, sdl.SensorTypeAccelerometer, [3]float32{g / 2, g, -g / 4}, &state) {
				t.Fatal("accel ignored")
			}
			r := state.(*ns2pro.InputState)
			if r.LX != ns2pro.StickCenter || r.RY != ns2pro.StickCenter {
				t.Fatal("missing neutral sticks")
			}
			r.Buttons = ns2pro.ButtonB
			r.LX = 900
			if !updateSwitchMotion(tc.kind, sdl.SensorTypeGyroscope, [3]float32{math.Pi / 2, math.Pi, -math.Pi / 4}, &state) {
				t.Fatal("gyro ignored")
			}
			if state != r || r.Buttons != ns2pro.ButtonB || r.LX != 900 {
				t.Fatal("lost input state")
			}
			if got := [3]int16{r.AccelX, r.AccelY, r.AccelZ}; got != tc.accel {
				t.Errorf("accel %v, want %v", got, tc.accel)
			}
			if got := [3]int16{r.GyroX, r.GyroY, r.GyroZ}; got != tc.gyro {
				t.Errorf("gyro %v, want %v", got, tc.gyro)
			}
			prev := *r
			for _, bad := range []float64{math.NaN(), math.Inf(1), math.Inf(-1)} {
				if updateSwitchMotion(tc.kind, sdl.SensorTypeGyroscope, [3]float32{1, float32(bad), 2}, &state) || prev != *r {
					t.Fatal("non-finite event applied")
				}
			}
			if updateSwitchMotion(tc.kind, sdl.SensorType(-1), [3]float32{}, &state) || prev != *r {
				t.Fatal("unknown sensor applied")
			}
			if !updateSwitchMotion(tc.kind, sdl.SensorTypeAccelerometer, [3]float32{1000, -1000, 1000}, &state) || r.AccelZ != math.MinInt16 || r.AccelY != math.MinInt16 {
				t.Fatal("clip negative")
			}
			if !updateSwitchMotion(tc.kind, sdl.SensorTypeGyroscope, [3]float32{-1000, 1000, -1000}, &state) || r.GyroZ != math.MaxInt16 || r.GyroY != math.MaxInt16 {
				t.Fatal("clip positive")
			}
		})
	}
}
