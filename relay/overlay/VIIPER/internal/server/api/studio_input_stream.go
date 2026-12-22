//go:build studio

package api

import (
	"bufio"
	"net"
)

// The reader which parsed the device path may already hold part or all of
// the next controller report. Keep the reader through the stream handoff.
type studioInputStream struct {
	net.Conn
	input *bufio.Reader
}

func (s *studioInputStream) Read(p []byte) (int, error) {
	return s.input.Read(p)
}
