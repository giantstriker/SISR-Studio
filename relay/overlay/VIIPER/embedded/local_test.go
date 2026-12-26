package embedded

import (
	"context"
	"encoding"
	"encoding/binary"
	"io"
	"net"
	"testing"
	"time"

	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/usbip"
	"github.com/Alia5/VIIPER/viiperclient"
)

func TestLocalSwitch(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	client, done, err := start(ctx, nil, "127.0.0.1:0", false)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := client.PingCtx(ctx); err != nil {
		t.Fatal(err)
	}
	bus, err := client.BusCreateCtx(ctx, 0)
	if err != nil {
		t.Fatal(err)
	}
	for _, kind := range []string{"keyboard", "mouse", "unknown", "dualsensepro"} {
		if _, err := client.DeviceAddCtx(ctx, bus.BusID, kind, nil); err == nil {
			t.Fatalf("unexpected output allowed: %s", kind)
		}
	}
	other, err := client.BusCreateCtx(ctx, 0)
	if err != nil {
		t.Fatal(err)
	}
	for _, m := range []struct {
		kind  string
		input encoding.BinaryMarshaler
	}{
		{"ns2pro", &ns2pro.InputState{}}, {"dualshock4", &dualshock4.InputState{}}, {"xbox360", &xbox360.InputState{}},
		{"dualsense", dualsense.NewInputState()}, {"dualsenseedge", dualsense.NewInputState()},
	} {
		s, d, err := client.AddDeviceAndConnect(ctx, bus.BusID, m.kind, nil)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := client.DeviceAddCtx(ctx, other.BusID, "xbox360", nil); err == nil {
			t.Fatal("second output accepted")
		}
		if err := s.SetWriteDeadline(time.Now().Add(time.Second)); err != nil {
			t.Fatal(err)
		}
		for range 100 {
			if err := s.WriteBinary(m.input); err != nil {
				t.Fatal(err)
			}
		}
		_ = s.Close()
		if _, err := client.DeviceRemoveCtx(ctx, bus.BusID, d.DevID); err != nil {
			t.Fatal(err)
		}
	}
	cancel()
	select {
	case err := <-done:
		if err != nil {
			t.Fatal(err)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("shutdown timeout")
	}
	if _, err := client.Ping(); err == nil {
		t.Fatal("closed session still accepting input")
	}
}

// Emulate the kernel's USB/IP import on an ephemeral loopback port. No system
// driver is attached. Keep both the control pipe and the imported device open
// while shutting down, as happens when switching from global to game mode.
func TestShutdownReleasesImportedGamepad(t *testing.T) {
	importedGamepad(t, false)
}

func TestHostDisconnectEndsOnlyItsOwnControlPipe(t *testing.T) {
	importedGamepad(t, true)
}

func importedGamepad(t *testing.T, dropHost bool) {
	for _, kind := range []string{"dualshock4", "ns2pro", "xbox360", "dualsense", "dualsenseedge"} {
		t.Run(kind, func(t *testing.T) {
			ctx, cancel := context.WithCancel(context.Background())
			defer cancel()
			ep, done, err := startEndpoint(ctx, nil, "127.0.0.1:0", false)
			if err != nil {
				t.Fatal(err)
			}
			client := viiperclient.NewLocal(ep)
			bus, err := client.BusCreateCtx(ctx, 0)
			if err != nil {
				t.Fatal(err)
			}
			stream, info, err := client.AddDeviceAndConnect(ctx, bus.BusID, kind, nil)
			if err != nil {
				t.Fatal(err)
			}
			defer stream.Close()
			usb := ep.server.USB()
			b := usb.GetBus(bus.BusID)
			metas := b.GetAllDeviceMetas()
			if len(metas) != 1 {
				t.Fatalf("got %d exported devices", len(metas))
			}
			life := b.GetDeviceContext(metas[0].Dev)
			if life == nil || life.Err() != nil {
				t.Fatal("device missing before shutdown")
			}
			conn, err := net.DialTimeout("tcp", usb.Addr(), time.Second)
			if err != nil {
				t.Fatal(err)
			}
			defer conn.Close()
			if err := conn.SetDeadline(time.Now().Add(3 * time.Second)); err != nil {
				t.Fatal(err)
			}
			request := usbip.MgmtHeader{Version: usbip.Version, Command: usbip.OpReqImport}
			if err := request.Write(conn); err != nil {
				t.Fatal(err)
			}
			if _, err := conn.Write(metas[0].Meta.USBBusID[:]); err != nil {
				t.Fatal(err)
			}
			var response usbip.MgmtHeader
			if err := binary.Read(conn, binary.BigEndian, &response); err != nil {
				t.Fatal(err)
			}
			if response.Command != usbip.OpRepImport || response.Status != 0 {
				t.Fatalf("USB/IP import failed: %+v", response)
			}
			if dropHost {
				_ = conn.Close()
				_ = stream.SetReadDeadline(time.Now().Add(2 * time.Second))
				if _, err := stream.Read(make([]byte, 1)); err != io.EOF && err != io.ErrClosedPipe {
					t.Fatalf("lost import must close the pipe: %v", err)
				}
				if life.Err() != nil {
					t.Fatal("USB reader bypassed the owner and removed its device")
				}
				if _, err := client.DeviceRemoveCtx(ctx, bus.BusID, info.DevID); err != nil {
					t.Fatal(err)
				}
				replacement, _, err := client.AddDeviceAndConnect(ctx, bus.BusID, kind, nil)
				if err != nil {
					t.Fatal(err)
				}
				defer replacement.Close()
				if err := replacement.SetWriteDeadline(time.Now().Add(time.Second)); err != nil {
					t.Fatal(err)
				}
				if len(b.Devices()) != 1 || life.Err() == nil {
					t.Fatal("invalid replacement lifetime")
				}
			}
			cancel()
			select {
			case err := <-done:
				if err != nil {
					t.Fatal(err)
				}
			case <-time.After(2 * time.Second):
				t.Fatal("USB/IP shutdown timeout")
			}
			if life.Err() == nil || len(usb.ListBuses()) != 0 || len(b.Devices()) != 0 {
				t.Fatal("exported device or bus survived shutdown")
			}
			// Drain the rest of the import reply. Only EOF is success; a
			// deadline error would mean the established socket leaked.
			if dropHost {
				return
			}
			if _, err := io.Copy(io.Discard, conn); err != nil {
				t.Fatalf("import socket did not close: %v", err)
			}
		})
	}
}

func TestDualShockDefaultIdle(t *testing.T) {
	d := new(dualshock4.DualShock4)
	if _, ok := d.HandleControl(0x21, 0x0a, 0, 0, 0, nil); !ok {
		t.Fatal("SET_IDLE not acknowledged")
	}
}
