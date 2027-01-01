package dualshock4

import (
	"context"
	"encoding/binary"
	"math"
	"testing"
	"testing/synctest"
	"time"
)

func TestRelaySixAxesAndClock(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		d := relayPad(t, true)
		if d.studioPacketSize() != 34 || relayPad(t, false).studioPacketSize() != 31 {
			t.Fatal("wire sizes")
		}
		send := func(tick uint16, x int16, lx int8) {
			s := InputState{GyroX: x, GyroY: -x, GyroZ: x, AccelX: -x, AccelY: x, AccelZ: -x, LX: lx}
			b := make([]byte, 34)
			binary.LittleEndian.PutUint16(b[31:], tick)
			b[33] = 1
			d.updateStudioPacket(&s, b)
		}
		send(65500, 7, 0)
		first := readRelay(t, d)
		time.Sleep(3 * time.Millisecond)
		send(152, 100, 10)
		send(528, -40, 20)
		b := readRelay(t, d)
		if delta := binary.LittleEndian.Uint16(b[10:]) - binary.LittleEndian.Uint16(first[10:]); delta != 564 {
			t.Fatalf("delta %d", delta)
		}
		if b[1] != 148 {
			t.Fatal("stick delayed")
		}
		for i, want := range []int16{7, -7, 7, -7, 7, -7} {
			if v := int16(binary.LittleEndian.Uint16(b[13+i*2:])); v != want {
				t.Fatalf("axis %d=%d", i, v)
			}
		}
		send(716, 30000, 0)
		time.Sleep(25 * time.Millisecond)
		send(904, -30000, 0)
		if v := int16(binary.LittleEndian.Uint16(readRelay(t, d)[13:])); v != -30000 {
			t.Fatal("stale motion", v)
		}
		send(1092, 1000, 0)
		d.updateStudioPacket(NewInputState(), make([]byte, 34))
		if v := binary.LittleEndian.Uint16(readRelay(t, d)[13:]); v != 0 {
			t.Fatal("release replayed motion")
		}
	})
}

func TestRelayCircleUnderUnevenPolling(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		d := relayPad(t, true)
		var x, y float64
		var last uint16
		polls := 0
		for i := 0; i < 1000; {
			n := []int{1, 2, 1, 5, 1, 1, 3, 2, 4}[polls%9]
			polls++
			n = min(n, 1000-i)
			for j := 0; j < n; j++ {
				time.Sleep(time.Millisecond)
				theta := float64(i) * math.Pi * 2 / 500
				s := InputState{GyroX: int16(10000 * math.Cos(theta)), GyroY: int16(10000 * math.Sin(theta))}
				d.updateTimed(&s, uint16(i*200), true)
				x -= float64(s.GyroX)
				y -= float64(s.GyroY)
				i++
			}
			b := readRelay(t, d)
			stamp := binary.LittleEndian.Uint16(b[10:])
			if polls > 1 && stamp-last != uint16(n*200) {
				t.Fatal("clock drift", stamp-last, n)
			}
			last = stamp
			x += float64(int16(binary.LittleEndian.Uint16(b[13:]))) * float64(n)
			y += float64(int16(binary.LittleEndian.Uint16(b[15:]))) * float64(n)
			if math.Hypot(x, y) > 800 {
				t.Fatal("circle error exceeds 0.1% radius", x, y)
			}
		}
	})
}

func TestRelayDoesNotIntegrateStaleRotation(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		d := relayPad(t, true)
		s := InputState{GyroX: 1600, GyroY: -1600, GyroZ: 800, AccelZ: 8192, LX: 42, L2: 255}
		d.updateTimed(&s, 200, true)
		readRelay(t, d)
		for range 6 {
			ctx, cancel := context.WithTimeout(context.Background(), 4*time.Millisecond)
			b := d.interruptInput(ctx)
			cancel()
			if len(b) != InputReportSize || b[1] != 170 || b[8] != 255 || binary.LittleEndian.Uint16(b[23:]) != 8192 {
				t.Fatalf("idle state %x", b)
			}
			for _, v := range b[13:19] {
				if v != 0 {
					t.Fatal("replayed motion")
				}
			}
		}
		d.updateTimed(&s, 5200, true)
		b := readRelay(t, d)
		if binary.LittleEndian.Uint16(b[13:]) != 1600 {
			t.Fatal("fresh motion lost")
		}
		time.Sleep(30 * time.Millisecond)
		d.updateTimed(&s, 11200, true)
		next := readRelay(t, d)
		if delta := binary.LittleEndian.Uint16(next[10:]) - binary.LittleEndian.Uint16(b[10:]); delta != 188 {
			t.Fatal("integrated a stalled interval", delta)
		}
	})
}
