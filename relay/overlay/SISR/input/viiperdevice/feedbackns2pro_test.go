package viiperdevice

import (
	"bufio"
	"bytes"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"io"
	"testing"
)

func TestNSFeedbackFrames(t *testing.T) {
	var buf bytes.Buffer
	for i := 0; i < 256; i++ {
		state := ns2pro.OutputState{Flags: byte(i), PlayerLedMask: byte(255 - i)}
		state.RightRumble[15] = byte(i)
		b, err := state.MarshalBinary()
		if err != nil {
			t.Fatal(err)
		}
		buf.Write(b)
	}
	r := bufio.NewReaderSize(&buf, 17)
	for i := 0; i < 256; i++ {
		msg, err := readNS2ProFeedback(r)
		if err != nil {
			t.Fatal(err)
		}
		got := msg.(*ns2pro.OutputState)
		if got.Flags != byte(i) || got.PlayerLedMask != byte(255-i) || got.RightRumble[15] != byte(i) {
			t.Fatalf("bad frame %d", i)
		}
	}
	if _, err := readNS2ProFeedback(r); err != io.EOF {
		t.Fatal(err)
	}
}
