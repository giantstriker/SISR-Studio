package sensorupdated

import (
	"encoding"
	"math"
	"testing"

	"github.com/Alia5/SISR/sdl"
	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
)

// A relay DS4 advertises 16 counts per degree/second and 8192 counts/g.
// Reproduce the SDL event conversion independently of the encoder constants.
func TestRelayDS4NoGainOnAnyAxis(t *testing.T) {
	var ds4, ds5 encoding.BinaryMarshaler
	for n := math.MinInt16; n <= math.MaxInt16; n++ {
		raw := [3]int16{int16(n), int16(-1 - n), int16(n + 16384)}
		var gyro, accel [3]float32
		for i, x := range raw {
			gyro[i] = float32(float64(x) * math.Pi / (180 * 16))
			accel[i] = float32(float64(x) * 9.80665 / 8192)
		}
		updateSensorStateDS4(sdl.SensorTypeGyroscope, gyro, &ds4)
		updateSensorStateDS4(sdl.SensorTypeAccelerometer, accel, &ds4)
		s := ds4.(*dualshock4.InputState)
		if [3]int16{s.GyroX, s.GyroY, s.GyroZ} != raw || [3]int16{s.AccelX, s.AccelY, s.AccelZ} != raw {
			t.Fatalf("DS4 changed counts %v: %+v", raw, s)
		}
		updateSensorStateDualSense(sdl.SensorTypeGyroscope, gyro, &ds5)
		updateSensorStateDualSense(sdl.SensorTypeAccelerometer, accel, &ds5)
		d := ds5.(*dualsense.InputState)
		if [3]int16{d.AccelX, d.AccelY, d.AccelZ} != raw {
			t.Fatalf("DualSense changed acceleration %v: %+v", raw, d)
		}
		for i, v := range [3]int16{d.GyroX, d.GyroY, d.GyroZ} {
			target := min(32767.0, max(-32768.0, float64(raw[i])*16.384/16.0))
			if math.Abs(float64(v)-target) > 0.51 {
				t.Fatalf("DualSense gyro %d: %d vs %.4f", i, v, target)
			}
		}
	}
}
