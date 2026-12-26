package main

import (
	"bytes"
	"context"
	"errors"
	"io"
	"testing"
	"testing/iotest"
	"time"

	"github.com/Alia5/VIIPER/device/xbox360"
)

func TestMappedFrame(t *testing.T) {
	frame := []byte{0x21, 0x94, 0, 255, 0x00, 0x80, 0xff, 0x7f, 0x34, 0x12, 0xff, 0xff}
	got, err := readState(iotest.OneByteReader(bytes.NewReader(frame)))
	want := state{Buttons: xbox360.ButtonDPadUp | xbox360.ButtonBack | xbox360.ButtonGuide | xbox360.ButtonA | xbox360.ButtonY, RT: 255, LX: -32768, LY: 32767, RX: 0x1234, RY: -1}
	if err != nil || got != want {
		t.Fatalf("got %+v, %v", got, err)
	}
	if !bytes.Equal(got.BuildReport()[2:14], frame) {
		t.Fatal("Xbox wire report mismatch")
	}
}

func TestRejectMalformedFrame(t *testing.T) {
	for n := 0; n < 12; n++ {
		_, err := readState(bytes.NewReader(make([]byte, n)))
		if n == 0 && err != io.EOF || n > 0 && err != io.ErrUnexpectedEOF {
			t.Fatalf("size=%d err=%v", n, err)
		}
	}
	if _, err := readState(bytes.NewReader([]byte{0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0})); err == nil {
		t.Fatal("reserved bit accepted")
	}
}

func TestPipeEndNeutral(t *testing.T) {
	for _, partial := range []bool{false, true} {
		buf := make([]byte, 24)
		buf[1], buf[13] = 0x10, 0x20
		if partial {
			buf = append(buf, 0)
		}
		var out []state
		err := pump(context.Background(), packets(context.Background(), bytes.NewReader(buf)), nil, func(p state) error { out = append(out, p); return nil }, time.Second, time.Second*2)
		if partial && !errors.Is(err, io.ErrUnexpectedEOF) || !partial && err != nil {
			t.Fatal(err)
		}
		if len(out) != 3 || out[0].Buttons != xbox360.ButtonA || out[1].Buttons != xbox360.ButtonB || out[2] != (state{}) {
			t.Fatalf("wrong sequence %+v", out)
		}
	}
}

func TestIdleClearsHeldButtonsThenStops(t *testing.T) {
	q := make(chan packet, 1)
	q <- packet{pad: state{Buttons: xbox360.ButtonA}}
	var got []state
	err := pump(context.Background(), q, nil, func(p state) error { got = append(got, p); return nil }, 10*time.Millisecond, 200*time.Millisecond)
	if err == nil || len(got) != 3 || got[0].Buttons == 0 || got[1] != (state{}) || got[2] != (state{}) {
		t.Fatalf("idle handling %v %v", err, got)
	}
}

func TestHostDropAndWriteFailure(t *testing.T) {
	fault := errors.New("simulated disconnect")
	for _, writeFailure := range []bool{false, true} {
		lost := make(chan error, 1)
		q := make(chan packet, 1)
		if writeFailure {
			q <- packet{pad: state{LT: 255}}
		} else {
			lost <- fault
		}
		cleared := false
		err := pump(context.Background(), q, lost, func(p state) error {
			if p != (state{}) {
				return fault
			}
			cleared = true
			return nil
		}, time.Second, time.Second*2)
		if !errors.Is(err, fault) || !cleared {
			t.Fatalf("fault handling: %v, cleared=%v", err, cleared)
		}
	}
}

func TestSwitchMapping(t *testing.T) {
	n := nsFrame(state{Buttons: 0x1001, LX: -32768, RY: 32767, RT: 30})
	if n.Buttons != 1|1<<11|1<<5 || n.LX != 0 || n.RY != 4095 || n.LY != 2048 || n.RX != 2048 {
		t.Fatal(n)
	}
}
