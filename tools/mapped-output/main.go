// The private relay consumes one canonical 64-byte report per event. Legacy
// output helpers still receive the already-mapped 12-byte state.
package main

import (
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"os"
	"os/signal"
	"syscall"
	"time"

	"github.com/Alia5/VIIPER/device"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/embedded"
	"github.com/Alia5/VIIPER/viiperclient"
)

const sourceDS4Serial = dualshock4.MappedSourceSerial

func sourceDS4Options() *device.CreateOptions {
	return &device.CreateOptions{DeviceSpecific: fmt.Sprintf(`{"serial_number":%q}`, sourceDS4Serial)}
}

func sourceDS4Writer(stream *viiperclient.DeviceStream) func(*dualshock4.InputState) error {
	return func(d *dualshock4.InputState) error {
		if err := stream.SetWriteDeadline(time.Now().Add(250 * time.Millisecond)); err != nil {
			return err
		}
		return stream.WriteBinary(d)
	}
}

type state = xbox360.InputState

func readState(r io.Reader) (state, error) {
	var frame [12]byte
	if _, err := io.ReadFull(r, frame[:]); err != nil {
		return state{}, err
	}
	get := binary.LittleEndian.Uint16
	buttons := get(frame[:])
	if buttons&0x0800 != 0 {
		return state{}, errors.New("reserved XInput button bit")
	}
	return state{Buttons: uint32(buttons), LT: frame[2], RT: frame[3], LX: int16(get(frame[4:])), LY: int16(get(frame[6:])), RX: int16(get(frame[8:])), RY: int16(get(frame[10:]))}, nil
}

type packet struct {
	pad state
	err error
}

// Keep at most one pending frame. Backpressure cannot build an unbounded queue.
func packets(ctx context.Context, in io.Reader) <-chan packet {
	ch := make(chan packet)
	go func() {
		for {
			pad, err := readState(in)
			select {
			case <-ctx.Done():
				return
			case ch <- packet{pad, err}:
			}
			if err != nil {
				return
			}
		}
	}()
	return ch
}

func pump(ctx context.Context, frames <-chan packet, lost <-chan error, send func(state) error, idle, timeout time.Duration) (err error) {
	defer func() { err = errors.Join(err, send(state{})) }()
	neutral := time.NewTimer(idle)
	limit := time.NewTimer(timeout)
	defer neutral.Stop()
	defer limit.Stop()
	for {
		select {
		case <-ctx.Done():
			return nil
		case p := <-frames:
			if p.err == io.EOF {
				return nil
			}
			if p.err != nil {
				return p.err
			}
			if err := send(p.pad); err != nil {
				return err
			}
			neutral.Reset(idle)
			limit.Reset(timeout)
		case <-neutral.C:
			if err := send(state{}); err != nil {
				return err
			}
		case <-limit.C:
			return errors.New("Studio heartbeat timed out")
		case err := <-lost:
			return errors.Join(errors.New("mapped output disconnected"), err)
		}
	}
}

var errDetach = errors.New("USB/IP detach failed")
var errBinding = errors.New("USB/IP binding not confirmed")

func nsFrame(p state) *ns2pro.InputState {
	n := ns2pro.NewInputState()
	for bit, mask := range [...]uint32{ns2pro.ButtonUp, ns2pro.ButtonDown, ns2pro.ButtonLeft, ns2pro.ButtonRight, ns2pro.ButtonPlus, ns2pro.ButtonMinus, ns2pro.ButtonLeftStick, ns2pro.ButtonRightStick, ns2pro.ButtonL, ns2pro.ButtonR, ns2pro.ButtonHome, 0, ns2pro.ButtonB, ns2pro.ButtonA, ns2pro.ButtonY, ns2pro.ButtonX} {
		if p.Buttons&(1<<bit) != 0 {
			n.Buttons |= mask
		}
	}
	if p.LT >= 30 {
		n.Buttons |= ns2pro.ButtonZL
	}
	if p.RT >= 30 {
		n.Buttons |= ns2pro.ButtonZR
	}
	axis := func(v int16) uint16 { return uint16((int32(v) + 32768) >> 4) }
	n.LX, n.LY, n.RX, n.RY = axis(p.LX), axis(p.LY), axis(p.RX), axis(p.RY)
	return n
}
func psFrame(p state) *dualshock4.InputState {
	d := dualshock4.NewInputState()
	d.DPad = uint8(p.Buttons & 15)
	for bit, mask := range [...]uint16{dualshock4.ButtonOptions, dualshock4.ButtonShare, dualshock4.ButtonL3, dualshock4.ButtonR3, dualshock4.ButtonL1, dualshock4.ButtonR1, dualshock4.ButtonPS, 0, dualshock4.ButtonCross, dualshock4.ButtonCircle, dualshock4.ButtonSquare, dualshock4.ButtonTriangle} {
		if p.Buttons&(1<<(bit+4)) != 0 {
			d.Buttons |= mask
		}
	}
	d.L2, d.R2 = p.LT, p.RT
	if p.LT >= 30 {
		d.Buttons |= dualshock4.ButtonL2
	}
	if p.RT >= 30 {
		d.Buttons |= dualshock4.ButtonR2
	}
	y := func(v int16) int8 { return int8(max(-128, min(127, (-int(v))>>8))) }
	d.LX, d.RX, d.LY, d.RY = int8(p.LX>>8), int8(p.RX>>8), y(p.LY), y(p.RY)
	return d
}
func rawDS4Frame(frame [64]byte) *dualshock4.InputState {
	d := dualshock4.NewInputState()
	d.LX = int8(int16(frame[1]) - 128)
	d.LY = int8(int16(frame[2]) - 128)
	d.RX = int8(int16(frame[3]) - 128)
	d.RY = int8(int16(frame[4]) - 128)
	switch frame[5] & 0x0F {
	case 0:
		d.DPad = dualshock4.DPadUp
	case 1:
		d.DPad = dualshock4.DPadUp | dualshock4.DPadRight
	case 2:
		d.DPad = dualshock4.DPadRight
	case 3:
		d.DPad = dualshock4.DPadDown | dualshock4.DPadRight
	case 4:
		d.DPad = dualshock4.DPadDown
	case 5:
		d.DPad = dualshock4.DPadDown | dualshock4.DPadLeft
	case 6:
		d.DPad = dualshock4.DPadLeft
	case 7:
		d.DPad = dualshock4.DPadUp | dualshock4.DPadLeft
	default:
		d.DPad = 0
	}
	d.Buttons = uint16(frame[5]&0xF0) | (uint16(frame[6]) << 8)
	if frame[7]&0x01 != 0 {
		d.Buttons |= dualshock4.ButtonPS
	}
	if frame[7]&0x02 != 0 {
		d.Buttons |= dualshock4.ButtonTouchpadClick
	}
	d.L2 = frame[8]
	d.R2 = frame[9]
	d.GyroX = int16(binary.LittleEndian.Uint16(frame[13:15]))
	d.GyroY = int16(binary.LittleEndian.Uint16(frame[15:17]))
	d.GyroZ = int16(binary.LittleEndian.Uint16(frame[17:19]))
	d.AccelX = int16(binary.LittleEndian.Uint16(frame[19:21]))
	d.AccelY = int16(binary.LittleEndian.Uint16(frame[21:23]))
	d.AccelZ = int16(binary.LittleEndian.Uint16(frame[23:25]))
	// Match the native preview. An individual all-zero contact can be
	// finger ID zero at the origin, but two identical zero IDs are padding.
	if [8]byte(frame[35:43]) == [8]byte{} {
		return d
	}
	d.Touch1Active = (frame[35] & 0x80) == 0
	d.Touch1X = uint16(frame[36]) | (uint16(frame[37]&0x0F) << 8)
	d.Touch1Y = (uint16(frame[37]) >> 4) | (uint16(frame[38]) << 4)
	d.Touch2Active = (frame[39] & 0x80) == 0
	d.Touch2X = uint16(frame[40]) | (uint16(frame[41]&0x0F) << 8)
	d.Touch2Y = (uint16(frame[41]) >> 4) | (uint16(frame[42]) << 4)
	return d
}

func readRawDS4(r io.Reader) ([64]byte, error) {
	var frame [64]byte
	if _, err := io.ReadFull(r, frame[:]); err != nil {
		return frame, err
	}
	if frame[0] != 1 {
		return frame, errors.New("invalid DS4 USB input report ID")
	}
	return frame, nil
}

type rawPacket struct {
	frame [64]byte
	err   error
}

func rawPackets(ctx context.Context, in io.Reader) <-chan rawPacket {
	ch := make(chan rawPacket)
	go func() {
		for {
			f, err := readRawDS4(in)
			select {
			case <-ctx.Done():
				return
			case ch <- rawPacket{f, err}:
			}
			if err != nil {
				return
			}
		}
	}()
	return ch
}

func pumpRaw(ctx context.Context, frames <-chan rawPacket, lost <-chan error, send func(*dualshock4.InputState) error, idle, timeout time.Duration) (err error) {
	return pumpSource(ctx, frames, lost, func(f [64]byte) error {
		if f[0] == 0 {
			return send(dualshock4.NewInputState())
		}
		return send(rawDS4Frame(f))
	}, idle, timeout)
}

func pumpSource(ctx context.Context, frames <-chan rawPacket, lost <-chan error, send func([64]byte) error, idle, timeout time.Duration) (err error) {
	defer func() { err = errors.Join(err, send([64]byte{})) }()
	neutral := time.NewTimer(idle)
	limit := time.NewTimer(timeout)
	defer neutral.Stop()
	defer limit.Stop()
	for {
		select {
		case <-ctx.Done():
			return nil
		case p := <-frames:
			if p.err == io.EOF {
				return nil
			}
			if p.err != nil {
				return p.err
			}
			if err := send(p.frame); err != nil {
				return err
			}
			neutral.Reset(idle)
			limit.Reset(timeout)
		case <-neutral.C:
			if err := send([64]byte{}); err != nil {
				return err
			}
		case <-limit.C:
			return errors.New("Studio heartbeat timed out")
		case err := <-lost:
			return errors.Join(errors.New("source controller disconnected"), err)
		}
	}
}

func run() (err error) {
	ns := len(os.Args) == 2 && os.Args[1] == "--ns"
	ps := len(os.Args) == 2 && os.Args[1] == "--ps"
	relay, source := sourceFor(os.Args)
	model := "xbox360"
	var opts *device.CreateOptions
	if ps {
		model = "dualshock4"
	}
	if source {
		model, opts = relay.model, relay.options()
	}
	if ns {
		model = "ns2pro"
	}
	kind, e := syscall.GetFileType(syscall.Handle(os.Stdin.Fd()))
	if e != nil || kind != syscall.FILE_TYPE_PIPE || (!ns && !ps && !source && len(os.Args) != 1) {
		return errors.New("expected private Studio stdin pipe")
	}
	// The initial frame gates attachment. Never replay an old button after startup.
	if source {
		if _, err = readRawDS4(os.Stdin); err != nil {
			return err
		}
	} else {
		if _, err = readState(os.Stdin); err != nil {
			return err
		}
	}
	sigCtx, stopSignals := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stopSignals()
	ctx, cancel := context.WithCancel(sigCtx)
	defer cancel()
	var preExisting map[string]struct{}
	if source {
		preExisting, err = relay.snapshotHIDs()
		if err != nil {
			return errors.Join(errBinding, err)
		}
	}
	client, done, service, err := embedded.StartMapped(ctx, slog.New(slog.NewTextHandler(os.Stderr, nil)))
	if err != nil {
		return err
	}
	defer func() {
		cancel()
		select {
		case stopErr := <-done:
			err = errors.Join(err, stopErr)
		case <-time.After(5 * time.Second):
			err = errors.Join(err, errors.New("USB shutdown timeout"))
		}
	}()
	bus, err := client.BusCreateCtx(ctx, 0)
	if err != nil {
		return err
	}
	stream, info, err := client.AddDeviceAndConnect(ctx, bus.BusID, model, opts)
	if err != nil {
		return err
	}
	// Snapshot the native binding before READY. Re-check it while both the
	// server and stream are still live, never after the TCP port was released.
	owner, lookupErr := claim(service, fmt.Sprintf("%d-%s", bus.BusID, info.DevID), model)
	defer func() {
		if owner != nil {
			if de := owner.release(); de == nil {
				// A normal detach can retire the device from the stream callback.
				// The outer session cleanup removes any remaining bus.
				_ = stream.Close()
				return
			} else {
				err = errors.Join(err, errDetach, de)
			}
		}
		_ = stream.Close()
		cleanup, stop := context.WithTimeout(ctx, 3*time.Second)
		defer stop()
		_, removeErr := client.DeviceRemoveCtx(cleanup, bus.BusID, info.DevID)
		err = errors.Join(err, removeErr)
	}()
	if lookupErr != nil {
		return errors.Join(errBinding, lookupErr)
	}
	lost := make(chan error, 1)
	if source {
		sendRaw := relay.writer(stream)
		if err = sendRaw([64]byte{}); err != nil {
			return err
		}
		hidID, hidErr := relay.waitHID(5*time.Second, preExisting)
		if hidErr != nil {
			return errors.Join(errBinding, hidErr)
		}
		if _, err = fmt.Fprintf(os.Stdout, "READY %s\n", hidID); err != nil {
			return err
		}
		if relay.model != "dualshock4" {
			// Game-facing feedback is owned by the engine. Drain this private
			// source stream so a host LED or output report cannot block it.
			go func() { _, readErr := io.Copy(io.Discard, stream); lost <- readErr }()
			return pumpSource(ctx, rawPackets(ctx, os.Stdin), lost, sendRaw, 500*time.Millisecond, 45*time.Second)
		}
		go func() {
			var out dualshock4.OutputState
			var lastLarge, lastSmall uint8
			first := true
			for {
				if rerr := binary.Read(stream, binary.LittleEndian, &out); rerr != nil {
					lost <- rerr
					return
				}
				if first || out.RumbleLarge != lastLarge || out.RumbleSmall != lastSmall {
					first = false
					lastLarge, lastSmall = out.RumbleLarge, out.RumbleSmall
					_, _ = fmt.Fprintf(os.Stdout, "RUMBLE %d %d\n", lastLarge, lastSmall)
				}
			}
		}()
		return pumpRaw(ctx, rawPackets(ctx, os.Stdin), lost, sourceDS4Writer(stream), 500*time.Millisecond, 45*time.Second)
	}
	go func() { _, err := io.Copy(io.Discard, stream); lost <- err }()
	var monitor *observer
	send := func(p state) error {
		if err := stream.SetWriteDeadline(time.Now().Add(250 * time.Millisecond)); err != nil {
			return err
		}
		if ns {
			return monitor.submit(stream, nsFrame(p))
		}
		if ps {
			return monitor.submit(stream, psFrame(p))
		}
		return monitor.submit(stream, &p)
	}
	if err = send(state{}); err != nil {
		return err
	}
	if _, err = fmt.Fprintln(os.Stdout, "READY"); err != nil {
		return err
	}
	monitor = startObserver(os.Stdout, model, os.Getenv("SISR_STUDIO_OUTPUT_GENERATION"))
	if monitor != nil {
		defer close(monitor.pending)
	}
	return pump(ctx, packets(ctx, os.Stdin), lost, send, 500*time.Millisecond, 2*time.Second)
}
func main() {
	if err := run(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		if errors.Is(err, errDetach) {
			os.Exit(4)
		}
		if errors.Is(err, errBinding) {
			os.Exit(3)
		}
		os.Exit(1)
	}
}
