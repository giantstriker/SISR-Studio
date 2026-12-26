package input

import (
	"context"
	"errors"
	"fmt"
	"log/slog"
	"net"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/Alia5/SISR/config"
	"github.com/Alia5/SISR/input/viiperdevice"
	"github.com/Alia5/SISR/sdl"
	"github.com/Alia5/VIIPER/viiperclient"
)

type ViiperBridge interface {
	CreateDevice(ctx context.Context, gamepadID sdl.GamepadID, deviceType string) (chan *viiperdevice.Device, chan error)
	IsCreateDeviceScheduled(gamepadID sdl.GamepadID) bool
	Ping(ctx context.Context) (*viiperclient.PingResponse, error)
	Info() *viiperclient.PingResponse
	Ready() bool
	ResolvedAddressAndPort() string
	IsLoopbackAddress() bool
	WaitForShutdown() error
}

const minSupportedVIIPERVersion = "v0.9.0"
const expectedServerName = "VIIPER"
const defaultDeviceType = "xbox360"
const defaultAddress = "localhost:3242"
const startupPingTimeout = 1 * time.Second

var ErrOutputRelease = errors.New("controller output release failed")
var ErrInvalidViiperServer = errors.New("invalid VIIPER server")
var ErrUnsupportedViiperVersion = errors.New("unsupported VIIPER version")

func NewViiperBridge(ctx context.Context, dl DeviceStore, cfg *config.Viiper) (ViiperBridge, error) {
	v := &viiperBridge{

		deviceList: dl,
		scheduled:  make(map[sdl.GamepadID]*createDeviceEntry),
		cfg:        cfg,
		shutdown:   ctx.Done(),
	}
	if err := v.connect(ctx, cfg); err != nil {
		return nil, err
	}
	return v, nil
}

type viiperBridge struct {
	embeddedServer   atomic.Bool
	embeddedDone     <-chan error
	stopEmbedded     context.CancelFunc
	releaseOnce      sync.Once
	releaseErr       error
	client           *viiperclient.Client
	busID            uint32
	viiperServerInfo *viiperclient.PingResponse
	deviceList       DeviceStore
	cfg              *config.Viiper

	scheduled                  map[sdl.GamepadID]*createDeviceEntry
	creationsDone              chan struct{}
	viiperServerSpawnAttempted bool
	shutdown                   <-chan struct{}

	mtx sync.Mutex
}

type createDeviceEntry struct {
	deviceType   string
	createdChans []chan *viiperdevice.Device
	errorChans   []chan error
}

func (v *viiperBridge) CreateDevice(ctx context.Context, gamepadID sdl.GamepadID, deviceType string) (chan *viiperdevice.Device, chan error) {
	v.mtx.Lock()
	defer v.mtx.Unlock()

	// The Studio session uses slot zero and a single SDL consumer. Hand over
	// ownership synchronously: a buffered success could arrive after the
	// consumer canceled and finished its last non-blocking drain.
	studio := gamepadID == 0 && v.embeddedServer.Load()
	capacity := 1
	if studio {
		capacity = 0
	}
	deviceChan := make(chan *viiperdevice.Device, capacity)
	errorChan := make(chan error, 1)
	if v.embeddedShutdown() {
		errorChan <- context.Canceled
		return deviceChan, errorChan
	}
	if meh, ok := v.scheduled[gamepadID]; ok {
		if studio {
			errorChan <- errors.New("Studio controller creation already in progress")
			return deviceChan, errorChan
		}
		meh.deviceType = deviceType
		meh.createdChans = append(meh.createdChans, deviceChan)
		meh.errorChans = append(meh.errorChans, errorChan)
		return deviceChan, errorChan
	} else {
		if len(v.scheduled) == 0 {
			v.creationsDone = make(chan struct{})
		}
		v.scheduled[gamepadID] = &createDeviceEntry{
			deviceType:   deviceType,
			createdChans: []chan *viiperdevice.Device{deviceChan},
			errorChans:   []chan error{errorChan},
		}
	}
	go func() {
		defer func() {
			v.mtx.Lock()
			defer v.mtx.Unlock()
			delete(v.scheduled, gamepadID)
			if len(v.scheduled) == 0 {
				close(v.creationsDone)
			}
		}()

		busID, err := v.ensureBus(ctx)
		if err != nil {
			v.mtx.Lock()
			defer v.mtx.Unlock()
			for _, ch := range v.scheduled[gamepadID].errorChans {
				ch <- err
			}
			return
		}

		v.mtx.Lock()
		deviceType := v.scheduled[gamepadID].deviceType
		v.mtx.Unlock()
		if deviceType == "" {
			deviceType = defaultDeviceType
		}

		s, r, err := v.client.AddDeviceAndConnect(ctx, busID, deviceType, nil)
		closeFunc := func() error {
			// Embedded shutdown closes the whole USB bus, including all child devices.
			// Do not issue a late remove against a stopped or newly restarted listener.
			if v.embeddedShutdown() {
				return nil
			}
			_, err := v.client.DeviceRemoveCtx(context.Background(), r.BusID, r.DevID)
			return err
		}
		if err != nil {
			if r != nil {
				// DeviceAdd succeeded but the control stream did not open.
				err = errors.Join(err, closeFunc())
			}
			v.mtx.Lock()
			defer v.mtx.Unlock()
			for _, ch := range v.scheduled[gamepadID].errorChans {
				ch <- err
			}
			return
		}
		vd := viiperdevice.New(s, r, closeFunc)
		if studio {
			// Never hold the schedule mutex while waiting for the SDL poll.
			select {
			case deviceChan <- vd:
			case <-ctx.Done():
				_ = vd.Close()
				errorChan <- ctx.Err()
			case <-v.shutdown:
				_ = vd.Close()
				errorChan <- context.Canceled
			}
			return
		}
		v.mtx.Lock()
		defer v.mtx.Unlock()
		if err := ctx.Err(); err != nil {
			_ = vd.Close()
			for _, ch := range v.scheduled[gamepadID].errorChans {
				ch <- err
			}
			return
		}
		for _, ch := range v.scheduled[gamepadID].createdChans {
			ch <- vd
		}
	}()
	return deviceChan, errorChan
}

func (v *viiperBridge) IsCreateDeviceScheduled(gamepadID sdl.GamepadID) bool {
	v.mtx.Lock()
	defer v.mtx.Unlock()

	_, ok := v.scheduled[gamepadID]
	return ok
}

func (v *viiperBridge) Info() *viiperclient.PingResponse {
	v.mtx.Lock()
	defer v.mtx.Unlock()

	if v.viiperServerInfo != nil {
		vi := *v.viiperServerInfo
		return &vi
	}
	return nil
}

func (v *viiperBridge) Ping(ctx context.Context) (*viiperclient.PingResponse, error) {
	slog.Debug("Pinging VIIPER server...")
	resp, err := v.client.PingCtx(ctx)
	if err != nil {
		v.mtx.Lock()
		v.viiperServerInfo = nil
		if !v.embeddedServer.Load() && runtime.GOOS == "windows" && !v.viiperServerSpawnAttempted && v.cfg != nil {
			if isLoopbackAddress(v.cfg.Address) {
				v.viiperServerSpawnAttempted = true
				defer v.trySpawnViiperServer()
			}
		}
		v.mtx.Unlock()
		return nil, err
	}
	if resp.Server != expectedServerName {
		return nil, fmt.Errorf("%w: got %q, expected %q", ErrInvalidViiperServer, resp.Server, expectedServerName)
	}

	v.mtx.Lock()
	defer v.mtx.Unlock()
	v.viiperServerInfo = resp
	slog.Info("VIIPER server ping successful", "version", resp.Version)

	if !isVersionSupported(resp.Version) {
		return nil, fmt.Errorf("%w: got %q, need >= %q", ErrUnsupportedViiperVersion, resp.Version, minSupportedVIIPERVersion)
	}

	return resp, nil
}

func (v *viiperBridge) Ready() bool {
	v.mtx.Lock()
	defer v.mtx.Unlock()

	return v.viiperServerInfo != nil
}

func (v *viiperBridge) ResolvedAddressAndPort() string {
	if v.embeddedServer.Load() {
		return "in-process"
	}
	v.mtx.Lock()
	defer v.mtx.Unlock()

	if v.cfg != nil && v.cfg.Address != "" {
		ip, port, err := lookupIP(v.cfg.Address)
		if err != nil {
			slog.Error("Failed to lookup VIIPER address", "address", v.cfg.Address, "error", err)
			slog.Info("Returning as is...")
			return v.cfg.Address
		}
		return fmt.Sprintf("%s:%s", ip.String(), port)
	}
	return defaultAddress
}

func (v *viiperBridge) IsLoopbackAddress() bool {
	if v.embeddedServer.Load() {
		return true
	}
	v.mtx.Lock()
	defer v.mtx.Unlock()

	address := defaultAddress
	if v.cfg != nil && v.cfg.Address != "" {
		address = v.cfg.Address
	}

	return isLoopbackAddress(address)
}

func (v *viiperBridge) ensureBus(ctx context.Context) (busID uint32, err error) {
	v.mtx.Lock()
	defer v.mtx.Unlock()

	if v.busID == 0 {
		slog.Debug("No previous VIIPER bus used, creating new bus")
		bus, err := v.client.BusCreateCtx(ctx, 0)
		if err != nil {
			return 0, err
		}
		v.busID = bus.BusID
		slog.Info("Created VIIPER bus", "busID", v.busID)
		return v.busID, nil
	}

	busResp, err := v.client.BusListCtx(ctx)
	if err != nil {
		return 0, err
	}
	if !slices.Contains(busResp.Buses, v.busID) {
		slog.Warn("Created VIIPER bus not found; Recreating")
		bus, err := v.client.BusCreateCtx(ctx, v.busID)
		if err != nil {
			return 0, err
		}
		v.busID = bus.BusID
		slog.Info("Re-Created VIIPER bus", "busID", v.busID)
	}
	return v.busID, nil
}

func isVersionSupported(v string) bool {
	parts := strings.Split(v, ".")
	if len(parts) != 3 {
		return false
	}
	major, err := strconv.Atoi(strings.Trim(parts[0], "vV"))
	if err != nil {
		return false
	}
	minor, err := strconv.Atoi(parts[1])
	if err != nil {
		return false
	}
	patchPart := parts[2]
	for i, r := range patchPart {
		if r < '0' || r > '9' {
			patchPart = patchPart[:i]
			break
		}
	}
	if patchPart == "" {
		return false
	}
	patch, err := strconv.Atoi(patchPart)
	if err != nil {
		return false
	}

	minParts := strings.Split(minSupportedVIIPERVersion, ".")
	minMajor, _ := strconv.Atoi(strings.Trim(minParts[0], "vV"))
	minMinor, _ := strconv.Atoi(minParts[1])
	minPatch, _ := strconv.Atoi(minParts[2])

	if major < minMajor {
		return false
	}
	if major == minMajor && minor < minMinor {
		return false
	}
	if major == minMajor && minor == minMinor && patch < minPatch {
		return false
	}
	return true
}

func lookupIP(addr string) (net.IP, string, error) {
	host, port, splitErr := net.SplitHostPort(addr)
	if splitErr != nil {
		slog.Error(
			"Failed to split VIIPER address",
			"address", addr,
			"error", splitErr,
		)
		return nil, port, splitErr
	}
	ips, lookupErr := net.LookupIP(host)
	if lookupErr != nil {
		slog.Error(
			"Failed to lookup VIIPER address host",
			"host", host,
			"error", lookupErr,
		)
		return nil, port, lookupErr
	}
	return ips[0], port, nil
}

func isLoopbackAddress(addr string) bool {
	ip, _, err := lookupIP(addr)
	if err != nil {
		return false
	}
	return ip.IsLoopback()
}

func (v *viiperBridge) embeddedShutdown() bool {
	if !v.embeddedServer.Load() {
		return false
	}
	select {
	case <-v.shutdown:
		return true
	default:
		return false
	}
}

// The FFI worker owns the output lease. A slow kernel detach must not release
// it to the next session. The Rust UI observes this worker without joining it
// synchronously and has a separate, bounded application exit path.
func (v *viiperBridge) WaitForShutdown() error {
	if v.embeddedDone == nil {
		return nil
	}
	v.releaseOnce.Do(func() {
		if v.stopEmbedded != nil {
			v.stopEmbedded()
		}
		slow := time.NewTimer(3 * time.Second)
		defer slow.Stop()
		if err := v.awaitRelease(slow.C); err != nil {
			v.releaseErr = fmt.Errorf("%w: %w", ErrOutputRelease, err)
		}
	})
	return v.releaseErr
}

func (v *viiperBridge) awaitRelease(slow <-chan time.Time) error {
	var err error
	select {
	case err = <-v.embeddedDone:
	case <-slow:
		slog.Warn("Still waiting for embedded USB/IP devices to detach")
		slow = nil // warn only once across both phases
		err = <-v.embeddedDone
	}
	// The canceled endpoint rejects new creations. Wait for the last
	// owner to close any unclaimed device, even when the bus reported an error.
	v.mtx.Lock()
	done := v.creationsDone
	v.mtx.Unlock()
	if done != nil {
		select {
		case <-done:
		case <-slow:
			slog.Warn("Still waiting for pending controller creation to finish")
			<-done
		}
	}
	return err
}
