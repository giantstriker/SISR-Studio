package viiperdevice

import (
	"context"
	"encoding"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"sync"
	"sync/atomic"

	"github.com/Alia5/VIIPER/viiperclient"
)

const stateBufferSize = 32

type Type string

const (
	DeviceTypeUnknown       Type = "unknown"
	DeviceTypeXbox360       Type = "xbox360"
	DeviceTypeDualShock4    Type = "dualshock4"
	DeviceTypeDualSense     Type = "dualsense"
	DeviceTypeDualSenseEdge Type = "dualsenseedge"
	DeviceTypeNS1Pro        Type = "ns1pro"
	DeviceTypeNS2Pro        Type = "ns2pro"
	DeviceTypeKeyboard      Type = "keyboard"
	DeviceTypeMouse         Type = "mouse"
)

type Device struct {
	controlStream *viiperclient.DeviceStream
	deviceInfo    *viiperclient.Device

	closeFunc func() error
	closeOnce sync.Once

	DeviceCtx       context.Context
	deviceCtxCancel context.CancelFunc

	FeedbackCh    <-chan encoding.BinaryUnmarshaler
	FeedbackErrCh <-chan error
	rumble        atomic.Uint64
	effects       atomic.Pointer[Effects]

	state     encoding.BinaryMarshaler
	stateChan chan queuedState
	paddles   paddleStream
	menu      menuPress
	release   atomic.Pointer[queuedState]
	reports   reportHistory
	done      chan struct{}
}

func New(
	controlStream *viiperclient.DeviceStream,
	deviceInfo *viiperclient.Device,
	closeFunc func() error,
) *Device {
	stateChan := make(chan queuedState, stateBufferSize)
	deviceCtx, cancel := context.WithCancel(context.Background())

	decodeFeedback := readUnknownFeedback
	switch Type(deviceInfo.Type) {
	case DeviceTypeKeyboard:
		decodeFeedback = readKeyboardFeedback
	case DeviceTypeDualShock4:
		decodeFeedback = readDualShock4Feedback
	case DeviceTypeXbox360:
		decodeFeedback = readXbox360Feedback
	case DeviceTypeDualSense, DeviceTypeDualSenseEdge:
		decodeFeedback = readDualSenseFeedback
	case DeviceTypeNS1Pro, DeviceTypeNS2Pro:
		decodeFeedback = readNS2ProFeedback
	}

	feedbackCh, errCh := controlStream.StartReading(deviceCtx, stateBufferSize, decodeFeedback)

	d := &Device{
		controlStream:   controlStream,
		deviceInfo:      deviceInfo,
		closeFunc:       closeFunc,
		stateChan:       stateChan,
		DeviceCtx:       deviceCtx,
		deviceCtxCancel: cancel,
		FeedbackCh:      feedbackCh,
		FeedbackErrCh:   errCh,
		done:            make(chan struct{}),
	}
	d.SetOutputMapped(false)
	go d.handleState()
	return d
}

func (d *Device) Info() viiperclient.Device {
	return *d.deviceInfo
}

func (d *Device) Type() Type {
	return Type(d.deviceInfo.Type)
}

func (d *Device) State() *encoding.BinaryMarshaler {
	return &d.state
}

// func (d *Device) UpdateFromSDLGamepad(gp *sdl.Gamepad) {
// 	if gp == nil {
// 		slog.Warn("Attempted to update VIIPER device with nil gamepad")
// 		return
// 	}

// 	switch DeviceType(d.deviceInfo.Type) {
// 	case DeviceTypeXbox360:
// 		toXbox360State(gp, &d.state)
// 	case DeviceTypeDualShock4:
// 		toDualShock4State(gp, &d.state)
// 	// case DeviceTypeKeyboard:
// 	// 	state = toKeyboardState(gp)
// 	default:
// 		slog.Warn("Cant update unknown VIIPER device type", "device_type", d.deviceInfo.Type)
// 		return
// 	}
// }

func (d *Device) QueueStateSend() {
	if !d.FlushBridgePaddles() {
		d.queueState(false)
	}
}

func (d *Device) queueState(release bool) {
	if d.state == nil {
		slog.Warn("No VIIPER state available to marshal", "device_type", d.deviceInfo.Type)
		return
	}

	if d.IsClosed() {
		slog.Warn("Attempted to update VIIPER device after it was closed")
		return
	}

	data, err := d.marshalState()
	if err != nil {
		slog.Error("Failed to marshal VIIPER device state", "error", err)
		return
	}

	packet := queuedState{data: data, generation: d.reports.generation.Load(), release: release}
	if release {
		// A saturated queue may evict even the neutral barrier. Keep one
		// independent copy until the sole stream writer consumes it.
		d.release.Store(&queuedState{data: data, generation: packet.generation, release: true})
	}
	select {
	case <-d.done:
		slog.Warn("Attempted to update VIIPER device after it was closed")
		return
	case d.stateChan <- packet:
		return
	default:
		// Never lose a final paddle release when USB/IP is briefly busy.
		// Only the SDL thread produces these reports. The consumer may
		// already have made space since the first send attempt.
		select {
		case <-d.stateChan:
		default:
		}
		select {
		case <-d.done:
		case d.stateChan <- packet:
		}
	}
}

func (d *Device) handleState() {
	stream := d.controlStream

	for {
		select {
		case <-d.done:
			return
		case packet := <-d.stateChan:
			err := d.writeState(stream, packet)
			if err != nil {
				if d.IsClosed() {
					return
				}
				if errors.Is(err, io.ErrClosedPipe) {
					slog.Debug("VIIPER stream closed")
				} else {
					slog.Error("Failed to send state to VIIPER device", "error", err)
				}
				d.Close() //nolint
				return
			}
		}
	}
}

func (d *Device) writeState(stream io.Writer, packet queuedState) error {
	// Retired input that has not yet entered the stream must not cross
	// an SDL slot change. A queued release is still required before the
	// first frame of the newly paired device. In-flight writes cannot be
	// withdrawn, and publish independently checks their generation.
	if d.IsClosed() || (!packet.release && packet.generation != d.reports.generation.Load()) {
		return nil
	}
	if neutral := d.release.Swap(nil); neutral != nil {
		if err := d.completeWrite(stream, *neutral); err != nil {
			return err
		}
	}
	if packet.release || d.IsClosed() || packet.generation != d.reports.generation.Load() {
		return nil
	}
	return d.completeWrite(stream, packet)
}

func (d *Device) completeWrite(stream io.Writer, packet queuedState) error {
	n, err := stream.Write(packet.data)
	if err != nil {
		return err
	}
	if n != len(packet.data) {
		return fmt.Errorf("short write: wrote %d of %d bytes", n, len(packet.data))
	}
	if p, ok := decodeReport(d.Type(), packet.data); ok {
		d.reports.publish(packet.generation, p)
	}
	return nil
}

func (d *Device) IsClosed() bool {
	select {
	case <-d.done:
		return true
	default:
		return false
	}
}

func (d *Device) Close() error {
	var err error
	d.closeOnce.Do(func() {
		close(d.done)
		d.deviceCtxCancel()

		if d.controlStream != nil {
			err = d.controlStream.Close()

		}

		if d.closeFunc != nil {
			if rmErr := d.closeFunc(); rmErr != nil {
				slog.Error("Failed to remove VIIPER device", "error", rmErr)
			}
		}
	})

	return err
}
