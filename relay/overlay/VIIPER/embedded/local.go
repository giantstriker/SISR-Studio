package embedded

import (
	"context"
	"encoding/json"
	"fmt"
	"github.com/Alia5/VIIPER/device"
	_ "github.com/Alia5/VIIPER/device/ns1pro"
	"github.com/Alia5/VIIPER/internal/server/api"
	"github.com/Alia5/VIIPER/internal/server/usb"
	"github.com/Alia5/VIIPER/viiperclient"
	"log/slog"
	"net"
	"strings"
	"sync"
)

type endpoint struct {
	devices    sync.Mutex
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
		}
	}
	reqCtx, cancel := context.WithCancel(ctx)
	defer cancel()
	stop := context.AfterFunc(e.session, cancel)
	defer stop()
	var response api.Response
	err := h(&api.Request{Ctx: reqCtx, Params: params, Payload: body}, &response, e.logger)
	// Only the global output server owns this port. The independent
	// mapped source and test endpoints leave outputPort zero.
	if err == nil && e.outputPort != 0 && strings.HasSuffix(path, "/remove") && strings.HasPrefix(path, "bus/") && path != "bus/remove" {
		releasePortsForService(e.outputPort, e.logger)
	}
	return response.JSON, err
}

// Each stream belongs to its device, not the short-lived creation request.
func (e *endpoint) Open(ctx context.Context, id uint32, key string) (net.Conn, error) {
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
		client, server := net.Pipe()
		stopSession := context.AfterFunc(e.session, func() { _ = server.Close() })
		stopDevice := context.AfterFunc(usb.StudioHost(life), func() { _ = server.Close() })
		go func() {
			defer stopSession()
			defer stopDevice()
			defer server.Close()
			if err := api.DeviceStreamHandler(e.server.USB())(server, &dev, e.logger); err != nil && life.Err() == nil && e.session.Err() == nil {
				e.logger.Debug("VIIPER memory stream ended", "error", err)
			}
		}()
		return client, nil
	}
	return nil, fmt.Errorf("missing VIIPER device %d/%s", id, key)
}
