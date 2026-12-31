package input

import (
	"log/slog"
	"slices"
	"sync"
	"time"

	"github.com/Alia5/SISR/sdl"
)

type DeviceStore interface {
	OpenGamePad(id sdl.GamepadID) (*Device, error)
	CloseGamePad(id sdl.GamepadID) error
	DeviceForID(id sdl.GamepadID) (*Device, bool)
	Empty() bool
	Devices() []*Device
}

type deviceStore struct {
	devices         map[sdl.GamepadID]*Device
	deviceIdxOrder  []sdl.GamepadID
	checkSource     func(string) bool
	gyroPassthrough bool

	mtx sync.Mutex
}

func NewDeviceStore(check func(string) bool, gyroPassthrough bool) (DeviceStore, func(), error) {

	opener := &deviceStore{
		devices:         make(map[sdl.GamepadID]*Device),
		deviceIdxOrder:  make([]sdl.GamepadID, 0),
		checkSource:     check,
		gyroPassthrough: gyroPassthrough,
	}
	return opener, opener.quit, nil
}

func (ds *deviceStore) OpenGamePad(id sdl.GamepadID) (*Device, error) {
	ds.mtx.Lock()
	defer ds.mtx.Unlock()

	if dev, exists := ds.devices[id]; exists {
		return dev, nil
	}

	var dev *Device
	gp, err := sdl.OpenGamepad(id)
	if err != nil {
		return nil, err
	}
	defer func() {
		if ds.devices[id] != nil {
			ds.deviceIdxOrder = append(ds.deviceIdxOrder, id)
		}
	}()
	steamHandle := gp.GetSteamHandle()
	if !eligible(gp) {
		gp.Close()
		return nil, nil
	}
	now := time.Now()
	source := sourceBinding{
		path:      gp.Path(),
		model:     model(gp),
		check:     ds.checkSource,
		gihSource: isGihSourceSerial(gp.Serial()),
		xboxRelay: privateXbox(model(gp), gp.ProductVersion()),
	}
	if source.model.gordon() {
		source.handle = steamHandle
		if !source.physical(now) {
			gp.Close()
			return nil, nil
		}
		slog.Info("Verified Steam Controller mapped slot", "id", id)
	} else if steamHandle != 0 && source.path == "" {
		dev = ds.candidate(source.model, steamHandle)
	}
	if dev == nil {
		if source.model.valid() && source.physical(now) {
			dev = &Device{RealGamepad: gp, source: source}
			if ds.gyroPassthrough && !source.model.gordon() {
				enableSensors(gp, id)
			}
		} else if steamHandle != 0 {
			dev = ds.candidate(source.model, steamHandle)
		}
	}
	if dev == nil {
		gp.Close()
		return nil, nil
	}
	if steamHandle != 0 {
		dev.Lock()
		dev.source.handle = steamHandle
		dev.SteamVirtualGamepad = gp
		dev.Unlock()
	}
	ds.devices[id] = dev

	return dev, nil
}

func (ds *deviceStore) CloseGamePad(id sdl.GamepadID) error {
	ds.mtx.Lock()
	defer ds.mtx.Unlock()

	dev, ok := ds.devices[id]
	if !ok {
		return nil
	}
	dev.Lock()
	defer dev.Unlock()

	if dev.RealGamepad != nil && dev.SteamVirtualGamepad != nil && dev.RealGamepad.ID() == id && dev.SteamVirtualGamepad.ID() == id {
		slog.Info(
			"Closing gamepad",
			"id", id,
			"name", dev.RealGamepad.Name(),
			"type", "both (real + steam virtual; likely Xbox controller)",
			"steamHandle", dev.SteamVirtualGamepad.GetSteamHandle(),
		)
		dev.RealGamepad.Close()
		dev.RealGamepad = nil
		dev.SteamVirtualGamepad = nil
		dev.source.handle = 0
	} else {
		if dev.RealGamepad != nil && dev.RealGamepad.ID() == id {
			slog.Info(
				"Closing gamepad",
				"id", id,
				"name", dev.RealGamepad.Name(),
				"type", "real",
			)
			dev.RealGamepad.Close()
			dev.RealGamepad = nil
		}
		if dev.SteamVirtualGamepad != nil && dev.SteamVirtualGamepad.ID() == id {
			slog.Info(
				"Closing gamepad",
				"id", id,
				"name", dev.SteamVirtualGamepad.Name(),
				"type", "steam_virtual",
				"steamHandle", dev.SteamVirtualGamepad.GetSteamHandle(),
			)
			dev.SteamVirtualGamepad.Close()
			dev.SteamVirtualGamepad = nil
			dev.source.handle = 0
		}
	}

	delete(ds.devices, id)
	if idx := slices.Index(ds.deviceIdxOrder, id); idx >= 0 {
		ds.deviceIdxOrder = slices.Delete(ds.deviceIdxOrder, idx, idx+1)
	}
	if dev.RealGamepad == nil || dev.SteamVirtualGamepad == nil {
		dev.CheckOutputSource()
	}
	if dev.RealGamepad == nil && dev.SteamVirtualGamepad == nil {
		slog.Info("Device has no more gamepads, cleaning up...", "id", id)
		dev.Close()
	}
	return nil
}

func (ds *deviceStore) DeviceForID(id sdl.GamepadID) (*Device, bool) {
	ds.mtx.Lock()
	defer ds.mtx.Unlock()

	dev, ok := ds.devices[id]
	return dev, ok
}

func (ds *deviceStore) Devices() []*Device {
	ds.mtx.Lock()
	defer ds.mtx.Unlock()

	devices := make([]*Device, 0, len(ds.devices))
	for _, dev := range ds.devices {
		if dev != nil && !slices.Contains(devices, dev) {
			devices = append(devices, dev)
		}
	}
	return devices
}

func (ds *deviceStore) quit() {
	ds.mtx.Lock()
	defer ds.mtx.Unlock()
	ds.deviceIdxOrder = nil
	for id, dev := range ds.devices {
		if dev != nil {
			dev.Lock()
			dev.Close()
			dev.Unlock()
		}
		delete(ds.devices, id)
	}
}

func (ds *deviceStore) Empty() bool {
	ds.mtx.Lock()
	defer ds.mtx.Unlock()
	return len(ds.devices) == 0
}

func enableSensors(gp *sdl.Gamepad, id sdl.GamepadID) {
	hasGyro := gp.HasSensor(sdl.SensorTypeGyroscope)
	if hasGyro {
		enabled := gp.SetSensorEnabled(sdl.SensorTypeGyroscope, true)
		slog.Debug("Set gamepad gyro sensor enabled", "id", id, "enabled", enabled)
	}

	hasAccel := gp.HasSensor(sdl.SensorTypeAccelerometer)
	if hasAccel {
		enabled := gp.SetSensorEnabled(sdl.SensorTypeAccelerometer, true)
		slog.Debug("Set gamepad accelerometer sensor enabled", "id", id, "enabled", enabled)
	}
}
