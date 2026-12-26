//go:build windows

package embedded

import (
	"bytes"
	"log/slog"
	"strconv"
	"strings"
	"unsafe"

	"golang.org/x/sys/windows"
)

// usbip-win2 v0.9.8.1 include/usbip/vhci.h.
// Ports <= 0 have global semantics in that driver and are never valid here.
const (
	vhciListImports   = 0x22e008
	vhciReleaseImport = 0x22e004
)

type vhciBinding struct {
	Port    int32
	Hash    uint32
	Bus     [32]byte
	Service [32]byte
	Host    [1025]byte
}

type vhciImported struct {
	Where               vhciBinding
	ID                  uint32
	Speed               uint32
	VID, PID            uint16
	Serial              [16]byte
	SerialIndex, Events byte
}

type vhciInventory struct {
	Size uint32
	Rows [255]vhciImported
}

func openVHCIDrivers() ([]windows.Handle, error) {
	guid := windows.GUID{
		Data1: 0xb4030c06,
		Data2: 0xdc5f,
		Data3: 0x4fcc,
		Data4: [8]byte{0x87, 0xeb, 0xe5, 0x51, 0x5a, 0x09, 0x35, 0xc0},
	}
	paths, err := windows.CM_Get_Device_Interface_List("", &guid, 0)
	if err != nil {
		return nil, err
	}
	var handles []windows.Handle
	for _, p := range paths {
		name, err := windows.UTF16PtrFromString(p)
		if err != nil {
			continue
		}
		h, err := windows.CreateFile(
			name,
			windows.GENERIC_READ|windows.GENERIC_WRITE,
			windows.FILE_SHARE_READ|windows.FILE_SHARE_WRITE,
			nil,
			windows.OPEN_EXISTING,
			windows.FILE_ATTRIBUTE_NORMAL,
			0,
		)
		if err == nil && h != 0 {
			handles = append(handles, h)
		}
	}
	return handles, nil
}

func readVHCIImports(h windows.Handle) ([]vhciImported, error) {
	const stride = uint32(unsafe.Sizeof(vhciImported{}))
	if stride != 1132 {
		return nil, nil
	}
	table := new(vhciInventory)
	table.Size = 4 + stride
	var n uint32
	p := (*byte)(unsafe.Pointer(table))
	if err := windows.DeviceIoControl(h, vhciListImports, p, 4, p, uint32(unsafe.Sizeof(*table)), &n, nil); err != nil {
		return nil, err
	}
	if n < 4 || n > uint32(unsafe.Sizeof(*table)) || (n-4)%stride != 0 {
		return nil, nil
	}
	return table.Rows[:(n-4)/stride], nil
}

func cstr(field []byte) string {
	if i := bytes.IndexByte(field, 0); i >= 0 {
		field = field[:i]
	}
	return string(field)
}

var vhciSerialSeparators = strings.NewReplacer(":", "", "-", "")

func isProtectedGihSource(r vhciImported) bool {
	clean := vhciSerialSeparators.Replace(strings.ToLower(strings.TrimSpace(cstr(r.Serial[:]))))
	return strings.Contains(clean, "c1ea054cd4a1") ||
		strings.Contains(clean, "a1d44c05eac1") ||
		strings.Contains(clean, "gihsrcds4")
}

func matchesServicePort(r vhciImported, service uint16) bool {
	if r.Where.Port < 1 || r.Where.Port > 255 || isProtectedGihSource(r) {
		return false
	}
	host := strings.ToLower(strings.TrimSpace(cstr(r.Where.Host[:])))
	if host != "localhost" && host != "127.0.0.1" && host != "::1" {
		return false
	}
	return strings.TrimSpace(cstr(r.Where.Service[:])) == strconv.Itoa(int(service))
}

// releasePortsForService explicitly unplugs VHCI ports bound to localhost:<service>
// via IOCTL_USBIP_VHCI_UNPLUG (0x22e004), never touching Virtual Controller A (gihsrcds4).
func releasePortsForService(service uint16, logger *slog.Logger) {
	if service == 0 {
		return
	}
	handles, err := openVHCIDrivers()
	if err != nil {
		if logger != nil {
			logger.Debug("VHCI driver discovery failed", "service", service, "error", err)
		}
		return
	}
	for _, h := range handles {
		rows, err := readVHCIImports(h)
		if err != nil {
			if logger != nil {
				logger.Debug("VHCI import list failed", "service", service, "error", err)
			}
			_ = windows.CloseHandle(h)
			continue
		}
		for _, r := range rows {
			if !matchesServicePort(r, service) {
				continue
			}
			req := [2]uint32{8, uint32(r.Where.Port)}
			var n uint32
			if err := windows.DeviceIoControl(h, vhciReleaseImport, (*byte)(unsafe.Pointer(&req[0])), 8, nil, 0, &n, nil); err != nil {
				if logger != nil {
					logger.Warn("VHCI port release failed", "port", r.Where.Port, "service", service, "error", err)
				}
			} else if logger != nil {
				logger.Info("Released VHCI port", "port", r.Where.Port, "service", service)
			}
		}
		_ = windows.CloseHandle(h)
	}
}
