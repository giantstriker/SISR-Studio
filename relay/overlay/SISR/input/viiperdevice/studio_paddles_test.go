//go:build studio

package viiperdevice

import (
	"bytes"
	"io"
	"sync"
	"testing"
	"time"

	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/viiperclient"
)

func TestReleaseBarrierSurvivesFullReboundQueue(t *testing.T) {
	d := testPad(t)
	d.deviceInfo = &viiperclient.Device{Type: string(DeviceTypeXbox360)}
	d.stateChan = make(chan queuedState, 2)
	d.SetOutputMapped(true)
	d.Neutralize()
	neutral, _ := d.state.MarshalBinary()
	d.SetOutputMapped(true)
	state := xbox360.NewInputState()
	state.Buttons = 1
	d.state = state
	pressed, _ := d.state.MarshalBinary()
	for range 64 {
		d.QueueStateSend()
	}
	var out bytes.Buffer
	if err := d.writeState(&out, <-d.stateChan); err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(out.Bytes(), append(neutral, pressed...)) {
		t.Fatalf("neutral did not precede rebound: %x", out.Bytes())
	}
	out.Reset()
	if err := d.writeState(&out, <-d.stateChan); err != nil || !bytes.Equal(out.Bytes(), pressed) {
		t.Fatal("duplicate neutral", err)
	}
}
func TestBridgePaddlesReachOnlyAuthorizedEdgeAndSwitch2(t *testing.T) {
	for _, kind := range []Type{DeviceTypeXbox360, DeviceTypeDualShock4, DeviceTypeDualSense, DeviceTypeDualSenseEdge, DeviceTypeNS1Pro, DeviceTypeNS2Pro} {
		t.Run(string(kind), func(t *testing.T) {
			d := testPad(t)
			d.deviceInfo = &viiperclient.Device{Type: string(kind)}
			d.stateChan = make(chan queuedState, 64)
			d.SetOutputMapped(true)
			if d.PostBridgePaddles(1, 1) {
				t.Fatal("unverified relay accepted")
			}
			d.EnableBridgePaddles(true)
			switch kind {
			case DeviceTypeDualSenseEdge:
				s := dualsense.NewInputState()
				s.Buttons = dualsense.ButtonCross
				d.state = s
			case DeviceTypeNS2Pro:
				s := ns2pro.NewInputState()
				s.Buttons = ns2pro.ButtonB
				d.state = s
			default:
				if d.PostBridgePaddles(1, 1) {
					t.Fatalf("unsupported %s accepted", kind)
				}
				return
			}
			if d.PostBridgePaddles(0, 1) || d.PostBridgePaddles(1, 32) {
				t.Fatal("invalid accepted")
			}
			for _, mask := range []uint8{1, 2, 4, 8, 0} {
				if !d.PostBridgePaddles(1, mask) {
					t.Fatal("valid input rejected")
				}
			}
			if !d.FlushBridgePaddles() || len(d.stateChan) != 5 {
				t.Fatal("missed transition")
			}
			verify := func(extra uint32) {
				t.Helper()
				pkt := <-d.stateChan
				r, ok := decodeReport(kind, pkt.data)
				if !ok || r.keys != 1|extra {
					t.Fatalf("wire buttons %x, expected %x", r.keys, 1|extra)
				}
				if err := d.writeState(io.Discard, pkt); err != nil {
					t.Fatal(err)
				}
			}
			for i := 0; i < 4; i++ {
				n := i
				if kind == DeviceTypeNS2Pro {
					n %= 2
				}
				verify(1 << (18 + n))
			}
			verify(0)
			d.PostBridgePaddles(1, 1)
			d.QueueStateSend()
			verify(1 << 18)
			d.QueueStateSend() // unrelated sensor update
			verify(1 << 18)
			d.PostBridgePaddles(1, 2)
			d.PostBridgePaddles(2, 1)
			if d.PostBridgePaddles(1, 8) {
				t.Fatal("previous reader revived")
			}
			d.FlushBridgePaddles()
			verify(0)
			verify(1 << 18)
			d.paddles.at = time.Now().Add(-time.Second)
			d.FlushBridgePaddles()
			verify(0)
			if d.HasBridgeWork() {
				t.Fatal("expired input retained")
			}
			var wg sync.WaitGroup
			wg.Add(1)
			go func() {
				defer wg.Done()
				for i := range 4096 {
					d.PostBridgePaddles(2, uint8(i&15))
				}
			}()
			for range 200 {
				d.FlushBridgePaddles()
			}
			wg.Wait()
			d.PostBridgePaddles(2, 0)
			d.FlushBridgePaddles()
			if d.paddles.applied != 0 || d.HasBridgeWork() {
				t.Fatal("final release lost after overflow")
			}
			d.Neutralize()
			if d.PostBridgePaddles(2, 15) {
				t.Fatal("detached source accepted")
			}
		})
	}
}
