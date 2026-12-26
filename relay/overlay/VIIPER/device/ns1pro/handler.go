package ns1pro

import (
	"errors"
	"io"
	"log/slog"
	"net"

	"github.com/Alia5/VIIPER/device"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/internal/server/api"
	"github.com/Alia5/VIIPER/usb"
)

func init() {
	api.RegisterDevice("ns1pro", &handler{})
}

type handler struct{}

func (h *handler) CreateDevice(o *device.CreateOptions) (usb.Device, error) {
	return New(o)
}

func (h *handler) StreamHandler() api.StreamHandlerFunc {
	return func(conn net.Conn, dev *usb.Device, logger *slog.Logger) error {
		if dev == nil || *dev == nil {
			return errors.New("device is nil")
		}
		pad, ok := (*dev).(*NS1Pro)
		if !ok {
			return errors.New("device is not NS1Pro")
		}
		done := make(chan struct{})
		defer close(done)
		go func() {
			for {
				select {
				case <-done:
					return
				case fb := <-pad.FeedbackCh():
					if b, err := fb.MarshalBinary(); err == nil {
						if _, err := conn.Write(b); err != nil {
							return
						}
					}
				}
			}
		}()
		var st ns2pro.InputState
		for {
			if err := readInputState(conn, &st); err != nil {
				if errors.Is(err, io.EOF) || errors.Is(err, net.ErrClosed) {
					return nil
				}
				return err
			}
			pad.UpdateInputState(&st)
		}
	}
}

func (h *handler) UpdateMetaState(_ string, _ *usb.Device) error {
	return nil
}

func readInputState(r io.Reader, st *ns2pro.InputState) error {
	size := len(mustMarshal(ns2pro.NewInputState()))
	buf := make([]byte, size)
	if _, err := io.ReadFull(r, buf); err != nil {
		return err
	}
	return st.UnmarshalBinary(buf)
}

func mustMarshal(st *ns2pro.InputState) []byte {
	b, _ := st.MarshalBinary()
	return b
}
