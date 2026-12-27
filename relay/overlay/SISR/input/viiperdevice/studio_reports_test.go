//go:build studio

package viiperdevice

import (
	"bytes"
	"encoding"
	"encoding/binary"
	"errors"
	"io"
	"sync"
	"testing"

	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/viiperclient"
)

type incompleteWrite struct{ err error }

func (w incompleteWrite) Write(b []byte) (int, error) { return len(b) - 1, w.err }

func TestStudioReportStream(t *testing.T) {
	for _, tc := range []struct {
		kind             Type
		model            byte
		pressed, neutral encoding.BinaryMarshaler
		extra            uint32
	}{
		{DeviceTypeXbox360, 1, &xbox360.InputState{Buttons: xbox360.ButtonA | xbox360.ButtonGuide | xbox360.ButtonDPadUp, LT: 1, LX: -16384, LY: 16384, RX: 8192, RY: -8192}, xbox360.NewInputState(), 0},
		{DeviceTypeDualShock4, 2, &dualshock4.InputState{Buttons: dualshock4.ButtonCross | dualshock4.ButtonPS | dualshock4.ButtonTouchpadClick, DPad: dualshock4.DPadUp, L2: 1, LX: -64, LY: -64, RX: 32, RY: 32, Touch1Active: true}, dualshock4.NewInputState(), 1<<17 | 1<<23},
		{DeviceTypeNS2Pro, 3, &ns2pro.InputState{Buttons: ns2pro.ButtonB | ns2pro.ButtonHome | ns2pro.ButtonUp | ns2pro.ButtonZL | ns2pro.ButtonGL | ns2pro.ButtonC, LX: 1024, LY: 3072, RX: 2560, RY: 1536}, ns2pro.NewInputState(), 1<<18 | 1<<25},
		{DeviceTypeDualSense, 4, &dualsense.InputState{Buttons: dualsense.ButtonCross | dualsense.ButtonPS | dualsense.ButtonL2 | dualsense.ButtonMicMute, DPad: dualsense.DPadUp, LX: -64, LY: -64, RX: 32, RY: 32}, dualsense.NewInputState(), 1 << 22},
		{DeviceTypeDualSenseEdge, 5, &dualsense.InputState{Buttons: dualsense.ButtonCross | dualsense.ButtonPS | dualsense.ButtonEdgeR4 | dualsense.ButtonEdgeLFn, DPad: dualsense.DPadUp, L2: 1, LX: -64, LY: -64, RX: 32, RY: 32, Touch2Active: true}, dualsense.NewInputState(), 1<<19 | 1<<20 | 1<<24},
		{DeviceTypeNS1Pro, 6, &ns2pro.InputState{Buttons: ns2pro.ButtonB | ns2pro.ButtonHome | ns2pro.ButtonUp | ns2pro.ButtonZL | ns2pro.ButtonCapture | ns2pro.ButtonGL, LX: 1024, LY: 3072, RX: 2560, RY: 1536}, ns2pro.NewInputState(), 1 << 17},
	} {
		t.Run(string(tc.kind), func(t *testing.T) {
			d := testPad(t)
			d.deviceInfo = &viiperclient.Device{Type: string(tc.kind)}
			d.stateChan = make(chan queuedState, 4)
			d.SetOutputMapped(true)
			id := d.reports.generation.Load()
			b := make([]byte, OutputBufferSize)
			send := func(state encoding.BinaryMarshaler) queuedState {
				d.state = state
				d.QueueStateSend()
				return <-d.stateChan
			}
			first := send(tc.neutral)
			for _, w := range []io.Writer{incompleteWrite{}, incompleteWrite{errors.New("closed")}} {
				if d.writeState(w, first) == nil || d.ReadOutput(b, 0) != 0 {
					t.Fatal("failed submission shown")
				}
			}
			if err := d.writeState(io.Discard, first); err != nil {
				t.Fatal(err)
			}
			if d.ReadOutput(b[:len(b)-1], 0) != 0 || d.ReadOutput(b, 0) != 24 || b[2] != 1 || binary.LittleEndian.Uint32(b[12:]) != 0 {
				t.Fatal("bad neutral frame")
			}
			cursor := uint64(id)<<32 | 1
			down := send(tc.pressed)
			for i := 0; i < len(down.data); i++ {
				if _, ok := decodeReport(tc.kind, down.data[:i]); ok {
					t.Fatalf("truncated report %d", i)
				}
			}
			for _, pkt := range []queuedState{down, down, send(tc.neutral)} {
				if err := d.writeState(io.Discard, pkt); err != nil {
					t.Fatal(err)
				}
			}
			if d.ReadOutput(b, cursor) != 48 || d.ReadOutput(b, cursor) != 48 {
				t.Fatal("short press lost or duplicated")
			}
			bits := uint32(1|1<<5|1<<11|1<<15) | tc.extra
			if b[0] != 1 || b[1] != tc.model || b[2] != 1 || b[3] != 0 || binary.LittleEndian.Uint32(b[4:]) != id || binary.LittleEndian.Uint32(b[8:]) != 2 ||
				binary.LittleEndian.Uint32(b[12:]) != bits || binary.LittleEndian.Uint32(b[36:]) != 0 {
				t.Fatalf("wrong wire frame %x, want keys %x", b[:48], bits)
			}
			for i, want := range []int16{-16384, -16384, 8192, 8192} {
				if v := int16(binary.LittleEndian.Uint16(b[16+2*i:])); v != want {
					t.Fatalf("axis %d: %d != %d", i, v, want)
				}
			}
			if d.ReadOutput(b, 0) != 24 || binary.LittleEndian.Uint32(b[12:]) != 0 {
				t.Fatal("replayed stale state on return")
			}
			d.Neutralize()
			var writes bytes.Buffer
			if d.writeState(&writes, down) != nil || writes.Len() != 0 || d.ReadOutput(b, cursor) != 0 {
				t.Fatal("late completion leaked across authorization")
			}
			if d.writeState(&writes, <-d.stateChan) != nil || !bytes.Equal(writes.Bytes(), first.data) || d.ReadOutput(b, cursor) != 24 || b[2] != 0 || binary.LittleEndian.Uint32(b[4:]) == id {
				t.Fatal("neutral and mapped states confused")
			}
			d.Neutralize()
			d.SetOutputMapped(true)
			writes.Reset()
			if d.writeState(&writes, <-d.stateChan) != nil || !bytes.Equal(writes.Bytes(), first.data) {
				t.Fatal("rapid rebind skipped release")
			}
			if d.ReadOutput(b, 0) != 0 {
				t.Fatal("new pair inherited previous USB state")
			}
			if d.writeState(io.Discard, send(tc.pressed)) != nil {
				t.Fatal("failed first press")
			}
			if err := d.Close(); err != nil || d.ReadOutput(b, 0) != 0 {
				t.Fatal("output after close")
			}
		})
	}
}
func TestReportsBoundedAndConcurrent(t *testing.T) {
	d := testPad(t)
	d.SetOutputMapped(true)
	id := d.reports.generation.Load()
	var wg sync.WaitGroup
	wg.Add(2)
	go func() {
		defer wg.Done()
		for i := 0; i < 4096; i++ {
			d.reports.publish(id, padReport{model: 1, keys: uint32(i % 2)})
		}
	}()
	go func() {
		defer wg.Done()
		var dst [OutputBufferSize]byte
		for range 1000 {
			n := d.ReadOutput(dst[:], uint64(id)<<32|1)
			if n%24 != 0 || n > len(dst) {
				t.Error("bad size")
				return
			}
		}
	}()
	wg.Wait()
	var b [OutputBufferSize]byte
	if d.ReadOutput(b[:], uint64(id)<<32|1) != len(b) || b[2] != 3 || binary.LittleEndian.Uint32(b[len(b)-12:]) != 1 {
		t.Fatal("overrun lost latest state")
	}
	if _, ok := decodeReport(DeviceTypeMouse, make([]byte, 32)); ok {
		t.Fatal("mouse accepted as gamepad")
	}
	if invertY(-32768) != 32767 || switchAxis(2048) != 0 {
		t.Fatal("overflow")
	}
}
