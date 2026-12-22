//go:build studio

package api

import (
	"bufio"
	"bytes"
	"io"
	"net"
	"testing"
	"time"
)

func TestStudioFirstInputReport(t *testing.T) {
	// Deliver a full frame or just its prefix with the path. The remaining
	// frame bytes arrive on a separate write.
	report := make([]byte, 62)
	for i := range report {
		report[i] = byte(i)
	}
	for _, n := range []int{0, 1, 15, 31, 62} {
		left, right := net.Pipe()
		if err := left.SetReadDeadline(time.Now().Add(time.Second)); err != nil {
			t.Fatal(err)
		}
		go func() {
			defer right.Close()
			_, _ = right.Write(append([]byte("bus/1/1\x00"), report[:n]...))
			if n < len(report) {
				_, _ = right.Write(report[n:])
			}
		}()
		r := bufio.NewReader(left)
		path, err := r.ReadString(0)
		if err != nil || path != "bus/1/1\x00" || r.Buffered() != n {
			t.Fatalf("header read %q, buffered %d, wanted %d, err %v", path, r.Buffered(), n, err)
		}
		stream := &studioInputStream{Conn: left, input: r}
		out := make([]byte, len(report))
		_, err = io.ReadFull(stream, out)
		_ = stream.Close()
		if err != nil || !bytes.Equal(out, report) {
			t.Fatalf("lost bytes at split %d: %v", n, err)
		}
	}
}
