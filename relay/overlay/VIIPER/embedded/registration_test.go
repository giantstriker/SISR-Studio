package embedded

import (
	"context"
	"fmt"
	"io"
	"log/slog"
	"testing"
	"time"

	"github.com/Alia5/VIIPER/device"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/internal/server/api"
	"github.com/Alia5/VIIPER/internal/server/api/handler"
	"github.com/Alia5/VIIPER/internal/server/usb"
	"github.com/Alia5/VIIPER/viiperclient"
)

// No TCP listener, USB/IP import or host driver is needed to exercise a
// registration that is removed in the middle of a synchronous add.
func memoryEndpoint(t *testing.T) (*endpoint, context.CancelFunc, uint32) {
	t.Helper()
	ctx, stop := context.WithCancel(context.Background())
	l := slog.New(slog.NewTextHandler(io.Discard, nil))
	s := usb.New(usb.ServerConfig{BusCleanupTimeout: time.Minute}, l, nil)
	a := api.New(s, "", api.ServerConfig{DeviceHandlerConnectTimeout: time.Minute}, l)
	ep := &endpoint{session: ctx, server: a, logger: l}
	r := a.Router()
	r.Register("bus/create", handler.BusCreate(s))
	r.Register("bus/{id}/add", ep.addDevice)
	r.Register("bus/{id}/remove", handler.BusDeviceRemove(s))
	t.Cleanup(func() {
		stop()
		ep.discardPending()
		for _, id := range s.ListBuses() {
			if err := drainBus(s, id); err != nil {
				t.Error(err)
			}
		}
		ep.streams.Wait()
	})
	b, err := viiperclient.NewLocal(ep).BusCreateCtx(ctx, 0)
	if err != nil {
		t.Fatal(err)
	}
	return ep, stop, b.BusID
}

func TestRegistrationDrainDuringAdd(t *testing.T) {
	for _, model := range []string{"dualshock4", "ns2pro"} {
		t.Run(model, func(t *testing.T) {
			ep, stop, id := memoryEndpoint(t)
			add, _ := ep.server.Router().Match(fmt.Sprintf("bus/%d/add", id))
			var serial any
			ep.server.Router().Register("test/{id}/add", func(req *api.Request, res *api.Response, l *slog.Logger) error {
				if err := add(req, res, l); err != nil {
					return err
				}
				serial = ep.server.USB().GetBus(id).Devices()[0].GetDeviceSpecificArgs()["serial_number"]
				// Stop between registration and Call observing the result.
				stop()
				return drainBus(ep.server.USB(), id)
			})
			_, err := ep.Call(context.Background(), fmt.Sprintf("test/%d/add", id), fmt.Sprintf("{\"type\":%q}", model))
			if err == nil || serial == nil {
				t.Fatalf("interrupted call: serial=%v error=%v", serial, err)
			}
			ep.streams.Wait()
			next, _, id2 := memoryEndpoint(t)
			c := viiperclient.NewLocal(next)
			pad, info, err := c.AddDeviceAndConnect(context.Background(), id2, model, nil)
			if err != nil {
				t.Fatal(err)
			}
			defer pad.Close()
			if got := info.DeviceSpecific["serial_number"]; got != serial {
				t.Fatalf("serial leaked on interrupted shutdown: next=%v expected=%v", got, serial)
			}
		})
	}
}

func TestRegistrationExpiryAndReusedSlot(t *testing.T) {
	ep, _, id := memoryEndpoint(t)
	ctx := context.Background()
	client := viiperclient.NewLocal(ep)
	previous, err := client.DeviceAddCtx(ctx, id, "dualshock4", nil)
	if err != nil {
		t.Fatal(err)
	}
	old := ep.pendingFor
	device.GetConnTimer(old).Reset(0)
	select {
	case <-old.Done():
	case <-time.After(2 * time.Second):
		t.Fatal("unopened registration not retired")
	}
	stream, next, err := client.AddDeviceAndConnect(ctx, id, "dualshock4", nil)
	if err != nil {
		t.Fatal(err)
	}
	defer stream.Close()
	if next.DevID != previous.DevID || next.DeviceSpecific["serial_number"] != dualshock4.DefaultSerialString {
		t.Fatalf("slot or serial still reserved: %+v", next)
	}
}

func TestRegistrationKeepsMappedIdentity(t *testing.T) {
	ep, _, id := memoryEndpoint(t)
	ctx := context.Background()
	client := viiperclient.NewLocal(ep)
	for _, model := range []string{"xbox360", "dualshock4", "dualsense", "dualsenseedge", "ns1pro", "ns2pro"} {
		var opts *device.CreateOptions
		if model == "dualshock4" {
			opts = &device.CreateOptions{DeviceSpecific: "{\"serial_number\":\"1111C1EA054CD4A1\"}"}
		}
		stream, info, err := client.AddDeviceAndConnect(ctx, id, model, opts)
		if err != nil {
			t.Fatal(err)
		}
		if info.Type != model || info.Vid == "" || info.Pid == "" || info.BusID != id {
			t.Fatalf("wrong virtual model: %+v", info)
		}
		if model == "dualshock4" && info.DeviceSpecific["serial_number"] != "1111C1EA054CD4A1" {
			t.Fatal("custom DS4 identity lost")
		}
		if _, err := client.DeviceAddCtx(ctx, id, model, nil); err == nil {
			t.Fatal("duplicate registration accepted")
		}
		_ = stream.Close()
		if _, err := client.DeviceRemoveCtx(ctx, id, info.DevID); err != nil {
			t.Fatal(err)
		}
	}
}
