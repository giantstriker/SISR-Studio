package embedded

import (
	"context"
	"encoding/json"
	"fmt"
	"log/slog"
	"strconv"

	"github.com/Alia5/VIIPER/device"
	"github.com/Alia5/VIIPER/internal/server/api"
	"github.com/Alia5/VIIPER/viiperclient"
)

// This is the single-device counterpart of the network BusDeviceAdd handler.
// Keep the device itself across a blocking host attach. Shutdown must be able
// to drain the exported bus to unblock that attach, so looking up the device
// after the handler returns can lose its serial reservation and disconnect.
func (e *endpoint) addDevice(req *api.Request, res *api.Response, logger *slog.Logger) error {
	id, err := strconv.ParseUint(req.Params["id"], 10, 32)
	if err != nil {
		return viiperclient.ErrBadRequest("invalid bus ID")
	}
	server := e.server.USB()
	bus := server.GetBus(uint32(id))
	if bus == nil {
		return viiperclient.ErrNotFound("missing VIIPER bus")
	}
	var input viiperclient.DeviceCreateRequest
	if json.Unmarshal([]byte(req.Payload), &input) != nil || input.Type == nil {
		return viiperclient.ErrBadRequest("invalid controller request")
	}
	switch *input.Type {
	case "ns1pro", "ns2pro", "dualshock4", "xbox360", "dualsense", "dualsenseedge":
	default:
		return viiperclient.ErrBadRequest("unsupported Studio output")
	}
	reg := api.GetRegistration(*input.Type)
	if reg == nil {
		return viiperclient.ErrBadRequest("unknown controller")
	}
	opts := device.CreateOptions{IDVendor: input.IDVendor, IDProduct: input.IDProduct}
	if input.DeviceSpecific != nil {
		b, err := json.Marshal(input.DeviceSpecific)
		if err != nil {
			return err
		}
		opts.DeviceSpecific = string(b)
	}
	dev, err := reg.CreateDevice(&opts)
	if err != nil {
		return viiperclient.ErrBadRequest(err.Error())
	}
	life, err := bus.Add(dev)
	if err != nil {
		// Creation already acquired model-specific resources.
		dead, cancel := context.WithCancel(context.Background())
		cancel()
		_ = e.newPipe(dev, dead).Close()
		return err
	}
	// Call holds the admission lock. Always let the stream handler perform
	// its normal cleanup, even if this device has since left the bus.
	defer func() {
		e.pendingFor = life
		e.pending = e.newPipe(dev, life)
	}()
	meta := device.GetDeviceMeta(life)
	if meta == nil {
		return viiperclient.ErrInternal("missing device metadata")
	}
	if req.Ctx.Err() != nil || e.session.Err() != nil || server.GetBus(uint32(id)) != bus {
		return context.Canceled
	}
	cfg := e.server.Config()
	if timer := device.GetConnTimer(life); timer != nil {
		timer.Reset(cfg.DeviceHandlerConnectTimeout)
		go func() {
			select {
			case <-life.Done():
				timer.Stop()
			case <-timer.C:
				// IDs can be reused immediately. Remove only this registration.
				_ = bus.Remove(dev)
			}
		}()
	}
	if cfg.AutoAttachLocalClient {
		if err := api.AttachLocalhostClient(req.Ctx, meta, server.GetListenPort(), cfg.AutoAttachWindowsNative, logger); err != nil {
			return viiperclient.ErrConflict(fmt.Sprintf("Failed to auto-attach device: %v", err))
		}
	}
	if life.Err() != nil || server.GetBus(uint32(id)) != bus {
		return context.Canceled
	}
	descriptor := dev.GetDescriptor().Device
	encoded, err := json.Marshal(viiperclient.Device{
		BusID: uint32(id), DevID: fmt.Sprint(meta.DevID),
		Vid: fmt.Sprintf("0x%04x", descriptor.IDVendor), Pid: fmt.Sprintf("0x%04x", descriptor.IDProduct),
		Type: *input.Type, DeviceSpecific: dev.GetDeviceSpecificArgs(),
	})
	if err == nil {
		res.JSON = string(encoded)
	}
	return err
}
