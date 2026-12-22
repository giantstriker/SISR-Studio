// Package embedded provides Studio with a single in-process controller endpoint.
// USB/IP is the only network listener started by this package.
package embedded

import (
	"context"
	"errors"
	"log/slog"
	"net"
	"syscall"
	"time"

	"github.com/Alia5/VIIPER/internal/codegen/common"
	"github.com/Alia5/VIIPER/internal/server/api"
	"github.com/Alia5/VIIPER/internal/server/api/handler"
	"github.com/Alia5/VIIPER/internal/server/usb"
	"github.com/Alia5/VIIPER/viiperclient"
)

// DefaultVersion is reported by the in-process server when no version was injected via ldflags.
const DefaultVersion = "v0.9.0"

// Start returns a session-scoped in-memory client. Only the USB/IP driver uses TCP.
func Start(ctx context.Context, logger *slog.Logger) (*viiperclient.Client, <-chan error, error) {
	client, done, err := start(ctx, logger, "127.0.0.1:3241", true)
	// Windows can assign the preferred port to an outgoing connection.
	// Only retry a bind error. Auto-attach reads the actual listener port.
	var op *net.OpError
	if errors.As(err, &op) && op.Op == "listen" &&
		(errors.Is(err, syscall.Errno(10013)) || errors.Is(err, syscall.Errno(10048))) {
		return start(ctx, logger, "127.0.0.1:0", true)
	}
	return client, done, err
}

func start(ctx context.Context, logger *slog.Logger, usbAddr string, attach bool) (*viiperclient.Client, <-chan error, error) {
	ep, done, err := startEndpoint(ctx, logger, usbAddr, attach)
	if err != nil {
		return nil, nil, err
	}
	return viiperclient.NewLocal(ep), done, nil
}

func startEndpoint(ctx context.Context, logger *slog.Logger, usbAddr string, attach bool) (*endpoint, <-chan error, error) {
	if logger == nil {
		logger = slog.Default()
	}
	if common.Version == "" {
		common.Version = DefaultVersion
	}
	const connectionTimeout = 30 * time.Second
	usbCfg := usb.ServerConfig{Addr: usbAddr, ConnectionTimeout: connectionTimeout, BusCleanupTimeout: 5 * time.Second}
	apiCfg := api.ServerConfig{
		DeviceHandlerConnectTimeout: 5 * time.Second,
		AutoAttachLocalClient:       attach,
		ConnectionTimeout:           connectionTimeout,
		PlatformOpts:                defaultPlatformOpts(),
	}
	logger.Info("Starting VIIPER USB-IP server", "addr", usbCfg.Addr)
	usbSrv := usb.New(usbCfg, logger, nil)
	usbErr := make(chan error, 1)
	go func() { usbErr <- usbSrv.ListenAndServe() }()
	select {
	case err := <-usbErr:
		if err == nil {
			err = errors.New("VIIPER USB-IP server stopped during startup")
		}
		return nil, nil, err
	case <-usbSrv.Ready():
	}

	apiSrv := api.New(usbSrv, apiCfg.Addr, apiCfg, logger)
	r := apiSrv.Router()
	r.Register("ping", handler.Ping())
	r.Register("bus/list", handler.BusList(usbSrv))
	r.Register("bus/create", handler.BusCreate(usbSrv))
	r.Register("bus/remove", handler.BusRemove(usbSrv))
	r.Register("bus/{id}/list", handler.BusDevicesList(usbSrv))
	r.Register("bus/{id}/add", handler.BusDeviceAdd(usbSrv, apiSrv))
	r.Register("bus/{id}/remove", handler.BusDeviceRemove(usbSrv))

	if attach && !api.CheckAutoAttachPrerequisites(apiCfg.AutoAttachWindowsNative, logger) {
		logger.Warn("VIIPER auto-attach prerequisites not met (is the USBIP driver installed?)")
	}
	session, cancel := context.WithCancel(ctx)
	ep := &endpoint{session: session, server: apiSrv, logger: logger}
	ch := make(chan error, 1)
	go func() {
		var serveErr error
		select {
		case <-ctx.Done():
			_ = usbSrv.Close()
			serveErr = <-usbErr
		case serveErr = <-usbErr:
		}
		cancel()
		// Close stops only the listener. Removing this server's own buses
		// cancels each device context, waking established USB/IP URB reads.
		// Publish completion only after in-flight attachments have drained.
		ep.devices.Lock()
		for _, id := range usbSrv.ListBuses() {
			serveErr = errors.Join(serveErr, usbSrv.RemoveBus(id))
		}
		ep.devices.Unlock()
		ch <- serveErr
	}()
	return ep, ch, nil
}
