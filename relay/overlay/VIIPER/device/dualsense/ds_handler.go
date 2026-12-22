package dualsense

import (
	"encoding/json"
	"io"
	"log/slog"
	"net"

	"github.com/Alia5/VIIPER/device"
	"github.com/Alia5/VIIPER/internal/server/api"
	"github.com/Alia5/VIIPER/usb"
)

func init() {
	api.RegisterDevice("dualsense", studioHandler{})
}

// Studio owns a single output. Keep one stable identity per model instead of
// sharing upstream's serial allocation maps with a disconnecting stream.
type studioHandler struct{ edge bool }

func (h studioHandler) CreateDevice(o *device.CreateOptions) (usb.Device, error) {
	return new(o, h.edge)
}

func (studioHandler) StreamHandler() api.StreamHandlerFunc {
	return func(conn net.Conn, dev *usb.Device, logger *slog.Logger) error {
		if dev == nil {
			return device.ErrWrongDeviceType
		}
		pad, ok := (*dev).(*DualSense)
		if !ok || pad == nil {
			return device.ErrWrongDeviceType
		}
		pad.SetOutputCallback(func(f OutputState) {
			data, err := f.MarshalBinary()
			if err == nil {
				_, err = conn.Write(data)
			}
			if err != nil {
				logger.Debug("DualSense feedback stream ended", "error", err)
				_ = conn.Close()
			}
		})
		defer pad.SetOutputCallback(nil)
		var buf [InputStateSize]byte
		for {
			if _, err := io.ReadFull(conn, buf[:]); err != nil {
				if err == io.EOF {
					return nil
				}
				return err
			}
			var state InputState
			if err := state.UnmarshalBinary(buf[:]); err != nil {
				return err
			}
			pad.UpdateInputState(&state)
		}
	}
}

func (studioHandler) UpdateMetaState(meta string, dev *usb.Device) error {
	if dev == nil {
		return device.ErrWrongDeviceType
	}
	pad, ok := (*dev).(*DualSense)
	if !ok || pad == nil {
		return device.ErrWrongDeviceType
	}
	pad.mtx.Lock()
	defer pad.mtx.Unlock()
	current := *pad.metaState
	if err := json.Unmarshal([]byte(meta), &current); err != nil {
		return err
	}
	pad.metaState = &current
	return nil
}
