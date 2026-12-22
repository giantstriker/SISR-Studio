//go:build windows && studio && rumbleprobe

// Diagnostic only. No Steam API, synthetic button input, or physical controller access.
package main

import (
	"context"
	"encoding"
	"encoding/binary"
	"errors"
	"flag"
	"fmt"
	"os"
	"os/signal"
	"time"

	"github.com/Alia5/SISR/input/viiperdevice"
	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/embedded"
	"github.com/Alia5/VIIPER/viiperclient"
)

func main() {
	attach := flag.Bool("attach", false, "temporarily attach neutral USB/IP controllers for feedback testing")
	mode := flag.String("mode", "all", "all, ns2pro, dualshock4, xbox360, dualsense, or dualsenseedge")
	flag.Parse()
	if !*attach {
		flag.Usage()
		return
	}
	if err := run(*mode); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}

func run(mode string) (err error) {
	type controller struct {
		name string
		idle encoding.BinaryMarshaler
	}
	controllers := []controller{
		{"ns2pro", ns2pro.NewInputState()},
		{"dualshock4", dualshock4.NewInputState()},
		{"xbox360", xbox360.NewInputState()},
		{"dualsense", dualsense.NewInputState()},
		{"dualsenseedge", dualsense.NewInputState()},
	}
	if mode != "all" {
		for _, pad := range controllers {
			if pad.name == mode {
				controllers = []controller{pad}
				break
			}
		}
		if len(controllers) != 1 {
			return fmt.Errorf("unknown mode %q", mode)
		}
	}
	ctx, cancel := signal.NotifyContext(context.Background(), os.Interrupt)
	defer cancel()
	client, done, err := embedded.Start(ctx, nil)
	if err != nil {
		return err
	}
	defer func() {
		cancel()
		err = errors.Join(err, <-done)
		fmt.Println("shutdown complete")
	}()
	bus, err := client.BusCreateCtx(ctx, 0)
	if err != nil {
		return err
	}
	for _, pad := range controllers {
		if err := sample(ctx, client, bus.BusID, pad.name, pad.idle); err != nil {
			return fmt.Errorf("%s: %w", pad.name, err)
		}
		select {
		case <-time.After(750 * time.Millisecond):
		case <-ctx.Done():
			return ctx.Err()
		}
	}
	return nil
}

func sample(ctx context.Context, client *viiperclient.Client, bus uint32, mode string, idle encoding.BinaryMarshaler) (err error) {
	stream, info, err := client.AddDeviceAndConnect(ctx, bus, mode, nil)
	if err != nil {
		return err
	}
	dev := viiperdevice.New(stream, info, nil)
	var events, active int
	var effects uint64
	defer func() {
		err = errors.Join(err, dev.Close())
		if ctx.Err() == nil {
			cleanup, stop := context.WithTimeout(ctx, 3*time.Second)
			defer stop()
			_, remove := client.DeviceRemoveCtx(cleanup, bus, info.DevID)
			err = errors.Join(err, remove)
		}
		fmt.Printf("mode=%s end events=%d nonzero=%d\n", mode, events, active)
	}()
	fmt.Printf("mode=%s begin vid=%s pid=%s dev=%s\n", mode, info.Vid, info.Pid, info.DevID)
	tick := time.NewTicker(8 * time.Millisecond)
	defer tick.Stop()
	timeout := time.NewTimer(10 * time.Second)
	defer timeout.Stop()
	for {
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-timeout.C:
			return nil
		case <-tick.C:
			if err := stream.SetWriteDeadline(time.Now().Add(time.Second)); err != nil {
				return err
			}
			if err := stream.WriteBinary(idle); err != nil {
				return err
			}
		case err := <-dev.FeedbackErrCh:
			return fmt.Errorf("feedback ended: %v", err)
		case frame, ok := <-dev.FeedbackCh:
			if !ok {
				return errors.New("feedback channel closed")
			}
			if packet := dev.CaptureRumble(frame); packet != 0 {
				events++
				if uint16(packet) != 0 {
					active++
				}
				fmt.Printf("mode=%s event=%d strong=%d weak=%d\n", mode, packet>>16, byte(packet), byte(packet>>8))
			}
			if packet := dev.EffectsPacket(); packet != [32]byte{} {
				if seq := binary.LittleEndian.Uint64(packet[:8]); seq != effects {
					effects = seq
					fmt.Printf("mode=%s effects=%d sides=%d right=%x left=%x\n", mode, seq, packet[8], packet[9:20], packet[20:31])
				}
			}
		}
	}
}
