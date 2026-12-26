package embedded

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"log/slog"
	"net"
	"strconv"
	"strings"
	"sync"

	"github.com/Alia5/VIIPER/device"
	_ "github.com/Alia5/VIIPER/device/ns1pro"
	"github.com/Alia5/VIIPER/internal/server/api"
	"github.com/Alia5/VIIPER/internal/server/usb"
	usbdev "github.com/Alia5/VIIPER/usb"
	"github.com/Alia5/VIIPER/viiperclient"
	"github.com/Alia5/VIIPER/virtualbus"
)

type endpoint struct {
	devices    sync.Mutex
	streams    sync.WaitGroup
	pending    net.Conn
	pendingFor context.Context
	outputPort uint16
	session    context.Context
	server     *api.Server
	logger     *slog.Logger
}

func (e *endpoint) Call(ctx context.Context, path, body string) (string, error) {
	if err := e.session.Err(); err != nil {
		return "", err
	}
	h, params := e.server.Router().Match(path)
	if h == nil {
		return "", fmt.Errorf("unknown VIIPER method %q", path)
	}
	var adding *virtualbus.VirtualBus
	// Serialize actual USB removal with admission, including asynchronous closes.
	if path == "bus/create" || strings.HasSuffix(path, "/add") || strings.HasSuffix(path, "/remove") {
		e.devices.Lock()
		defer e.devices.Unlock()
		// Shutdown may have won the lock while this request was queued.
		if err := e.session.Err(); err != nil {
			return "", err
		}
		if err := ctx.Err(); err != nil {
			return "", err
		}
		if strings.HasSuffix(path, "/add") {
			id, err := strconv.ParseUint(params["id"], 10, 32)
			if err != nil {
				return "", fmt.Errorf("invalid VIIPER bus")
			}
			adding = e.server.USB().GetBus(uint32(id))
			if adding == nil {
				return "", fmt.Errorf("missing VIIPER bus %d", id)
			}
			var req viiperclient.DeviceCreateRequest
			if err := json.Unmarshal([]byte(body), &req); err != nil || req.Type == nil {
				return "", fmt.Errorf("invalid controller request")
			}
			switch *req.Type {
			case "ns1pro", "ns2pro", "dualshock4", "xbox360", "dualsense", "dualsenseedge":
			default:
				return "", fmt.Errorf("unsupported Studio output")
			}
			for _, id := range e.server.USB().ListBuses() {
				if bus := e.server.USB().GetBus(id); bus != nil && len(bus.GetAllDeviceMetas()) != 0 {
					return "", fmt.Errorf("previous controller still attached")
				}
			}
			// Device removal cancels the old stream asynchronously. Its
			// handler releases per-model state (including the DS4 serial
			// table) on exit. Never overlap it with a new registration.
			e.streams.Wait()
			e.discardPending()
			if err := ctx.Err(); err != nil {
				return "", err
			}
			if err := e.session.Err(); err != nil {
				return "", err
			}
		}
	}
	reqCtx, cancel := context.WithCancel(ctx)
	defer cancel()
	stop := context.AfterFunc(e.session, cancel)
	defer stop()
	var response api.Response
	err := h(&api.Request{Ctx: reqCtx, Params: params, Payload: body}, &response, e.logger)
	if adding != nil {
		// The device handler owns the serial/MAC reservations, even if a
		// failed or canceled add never reaches Open. Start one pipe for the
		// registration and let its handler run the normal disconnect path.
		for _, dev := range adding.Devices() {
			if life := adding.GetDeviceContext(dev); life != nil {
				e.pendingFor = life
				e.pending = e.newPipe(dev, life)
			}
		}
		// Auto-attach can fail after registration, before the caller has
		// an ID to remove. No device existed on admission, and this call
		// holds the sole add/remove lock for this specific bus object.
		if err == nil {
			err = ctx.Err()
		}
		if err == nil {
			err = e.session.Err()
		}
		if err != nil {
			e.discardPending()
			for _, dev := range adding.Devices() {
				if removeErr := adding.Remove(dev); removeErr != nil && adding.GetDeviceContext(dev) != nil {
					err = errors.Join(err, removeErr)
				}
			}
			if e.outputPort != 0 && e.session.Err() == nil {
				releasePortsForService(e.outputPort, e.logger)
			}
			return "", err
		}
	}
	// Only the global output server owns this port. The independent
	// mapped source and test endpoints leave outputPort zero.
	if err == nil && e.outputPort != 0 && strings.HasSuffix(path, "/remove") && strings.HasPrefix(path, "bus/") && path != "bus/remove" {
		releasePortsForService(e.outputPort, e.logger)
	}
	return response.JSON, err
}

// Each stream belongs to its device, not the short-lived creation request.
func (e *endpoint) Open(ctx context.Context, id uint32, key string) (net.Conn, error) {
	// Register the pipe before shutdown takes the final admission barrier.
	e.devices.Lock()
	defer e.devices.Unlock()
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	if err := e.session.Err(); err != nil {
		return nil, err
	}
	bus := e.server.USB().GetBus(id)
	if bus == nil {
		return nil, fmt.Errorf("missing VIIPER bus %d", id)
	}
	for _, m := range bus.GetAllDeviceMetas() {
		if fmt.Sprint(m.Meta.DevID) != key {
			continue
		}
		dev := m.Dev
		life := bus.GetDeviceContext(dev)
		if life == nil || life.Err() != nil {
			break
		}
		if timer := device.GetConnTimer(life); timer != nil {
			timer.Stop()
		}
		if e.pendingFor != life || e.pending == nil {
			return nil, fmt.Errorf("VIIPER device already opened: %d/%s", id, key)
		}
		client := e.pending
		e.pending, e.pendingFor = nil, nil
		return client, nil
	}
	return nil, fmt.Errorf("missing VIIPER device %d/%s", id, key)
}

func (e *endpoint) discardPending() {
	if e.pending != nil {
		_ = e.pending.Close()
		e.pending, e.pendingFor = nil, nil
	}
}

func (e *endpoint) newPipe(dev usbdev.Device, life context.Context) net.Conn {
	client, server := net.Pipe()
	stopSession := context.AfterFunc(e.session, func() { _ = server.Close() })
	stopDevice := context.AfterFunc(usb.StudioHost(life), func() { _ = server.Close() })
	e.streams.Add(1)
	go func() {
		defer e.streams.Done()
		defer stopSession()
		defer stopDevice()
		defer server.Close()
		if err := api.DeviceStreamHandler(e.server.USB())(server, &dev, e.logger); err != nil && life.Err() == nil && e.session.Err() == nil {
			e.logger.Debug("VIIPER memory stream ended", "error", err)
		}
	}()
	return client
}
