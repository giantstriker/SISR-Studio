package main

import (
	"encoding"
	"io"
	"strconv"

	"github.com/Alia5/SISR/input/viiperdevice"
)

// An optional, one-way monitor on the parent pipe. A stalled UI must never
// block the USB endpoint. Source A never creates this observer.
type observer struct {
	kind       viiperdevice.Type
	owner, seq uint32
	pending    chan [24]byte
}

func startObserver(out io.Writer, kind, owner string) *observer {
	id, err := strconv.ParseUint(owner, 10, 32)
	if err != nil || id == 0 {
		return nil
	}
	q := make(chan [24]byte, 64)
	go func() {
		for packet := range q {
			if n, e := out.Write(packet[:]); e != nil || n != len(packet) {
				return
			}
		}
	}()
	return &observer{kind: viiperdevice.Type(kind), owner: uint32(id), pending: q}
}

func (o *observer) submit(w io.Writer, frame encoding.BinaryMarshaler) error {
	data, err := frame.MarshalBinary()
	if err != nil {
		return err
	}
	n, err := w.Write(data)
	if err != nil {
		return err
	}
	if n != len(data) {
		return io.ErrShortWrite
	}
	if o == nil {
		return nil
	}
	o.seq++
	b, ok := viiperdevice.EncodeOutput(o.kind, data, o.owner, o.seq)
	if !ok {
		return nil
	}
	select {
	case o.pending <- b:
	default:
		select {
		case <-o.pending:
		default:
		}
		// This is the sole producer and at least one slot is now free.
		o.pending <- b
	}
	return nil
}
