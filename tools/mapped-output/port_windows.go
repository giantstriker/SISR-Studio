package main

import (
	"bytes"
	"fmt"
	"golang.org/x/sys/windows"
	"strconv"
	"strings"
	"time"
	"unsafe"
)

// usbip-win2 v0.9.8.1 include/usbip/vhci.h. Refuse an incompatible ABI.
// Ports <= 0 have global semantics in that driver and are never valid here.
const (
	listImports   = 0x22e008
	releaseImport = 0x22e004
)

type binding struct {
	Port    int32
	Hash    uint32
	Bus     [32]byte
	Service [32]byte
	Host    [1025]byte
}
type imported struct {
	Where               binding
	ID                  uint32
	Speed               uint32
	VID, PID            uint16
	Serial              [16]byte
	SerialIndex, Events byte
}
type inventory struct {
	Size uint32
	Rows [255]imported
}
type sessionPort struct {
	h    windows.Handle
	item imported
}

func driver() (windows.Handle, error) {
	guid := windows.GUID{Data1: 0xb4030c06, Data2: 0xdc5f, Data3: 0x4fcc, Data4: [8]byte{0x87, 0xeb, 0xe5, 0x51, 0x5a, 0x09, 0x35, 0xc0}}
	paths, e := windows.CM_Get_Device_Interface_List("", &guid, 0)
	if e != nil {
		return 0, e
	}
	if len(paths) != 1 {
		return 0, fmt.Errorf("USB/IP controllers: %d", len(paths))
	}
	name, e := windows.UTF16PtrFromString(paths[0])
	if e != nil {
		return 0, e
	}
	return windows.CreateFile(name, windows.GENERIC_READ|windows.GENERIC_WRITE, windows.FILE_SHARE_READ|windows.FILE_SHARE_WRITE, nil, windows.OPEN_EXISTING, windows.FILE_ATTRIBUTE_NORMAL, 0)
}

func readImports(h windows.Handle) ([]imported, error) {
	const stride = uint32(unsafe.Sizeof(imported{}))
	if stride != 1132 {
		return nil, fmt.Errorf("unexpected import layout")
	}
	table := new(inventory)
	table.Size = 4 + stride
	var n uint32
	p := (*byte)(unsafe.Pointer(table))
	err := windows.DeviceIoControl(h, listImports, p, 4, p, uint32(unsafe.Sizeof(*table)), &n, nil)
	if err != nil {
		return nil, err
	}
	if n < 4 || n > uint32(unsafe.Sizeof(*table)) || (n-4)%stride != 0 {
		return nil, fmt.Errorf("inconsistent import table")
	}
	return table.Rows[:(n-4)/stride], nil
}
func exactField(field []byte, want string) bool {
	return len(want) > 0 && len(want) < len(field) && field[len(want)] == 0 && string(field[:len(want)]) == want
}
func matchImport(rows []imported, service uint16, bus string) (imported, error) {
	return matchModel(rows, service, bus, "xbox360")
}
func matchModel(rows []imported, service uint16, bus string, model string) (imported, error) {
	var target imported
	for _, r := range rows {
		if service == 0 || (!exactField(r.Where.Host[:], "127.0.0.1") && !exactField(r.Where.Host[:], "localhost")) || !exactField(r.Where.Service[:], strconv.Itoa(int(service))) || !exactField(r.Where.Bus[:], bus) {
			continue
		}
		if target.Where.Port != 0 || r.Where.Port < 1 || r.Where.Port > 255 || !validModel(r, model) {
			return imported{}, fmt.Errorf("ambiguous or invalid mapped import")
		}
		target = r
	}
	if target.Where.Port == 0 {
		return imported{}, fmt.Errorf("no matching local controller import")
	}
	return target, nil
}
func validModel(r imported, model string) bool {
	if model == "dualshock4" {
		return r.VID == 0x054c && r.PID == 0x09cc
	}
	if model == "ns2pro" {
		return r.VID == 0x057e && r.PID == 0x2069
	}
	return model == "xbox360" && r.VID == 0x045e && r.PID == 0x028e
}
func claim(service uint16, bus string, model string) (*sessionPort, error) {
	h, e := driver()
	if e != nil {
		return nil, e
	}
	rows, e := readImports(h)
	if e != nil {
		windows.CloseHandle(h)
		return nil, e
	}
	item, e := matchModel(rows, service, bus, model)
	if e != nil {
		windows.CloseHandle(h)
		return nil, e
	}
	return &sessionPort{h, item}, nil
}

// The driver writes NUL-terminated UTF-8 fields and does not promise
// stable storage after the terminator. Only compare meaningful bytes.
func canonical(r imported) imported {
	for _, field := range [][]byte{r.Where.Bus[:], r.Where.Host[:], r.Where.Service[:], r.Serial[:]} {
		if i := bytes.IndexByte(field, 0); i >= 0 {
			clear(field[i+1:])
		}
	}
	return r
}
func stillOwned(rows []imported, want imported) bool {
	port := want.Where.Port
	if port < 1 || port > 255 || (!validModel(want, "xbox360") && !validModel(want, "ns2pro") && !validModel(want, "dualshock4")) {
		return false
	}
	found := false
	for _, v := range rows {
		if v.Where.Port != port {
			continue
		}
		if found || canonical(v) != canonical(want) {
			return false
		}
		found = true
	}
	return found
}
func (s *sessionPort) release() error {
	defer windows.CloseHandle(s.h)
	rows, e := readImports(s.h)
	if e != nil {
		return e
	}
	if !stillOwned(rows, s.item) {
		return fmt.Errorf("mapped import expired or changed; no detach issued")
	}
	request := [2]uint32{8, uint32(s.item.Where.Port)}
	var n uint32
	return windows.DeviceIoControl(s.h, releaseImport, (*byte)(unsafe.Pointer(&request[0])), 8, nil, 0, &n, nil)
}

var (
	cfgmgr32                     = windows.NewLazySystemDLL("cfgmgr32.dll")
	cmLocateDevNode              = cfgmgr32.NewProc("CM_Locate_DevNodeW")
	cmGetParent                  = cfgmgr32.NewProc("CM_Get_Parent")
	cmGetDeviceID                = cfgmgr32.NewProc("CM_Get_Device_IDW")
	cmGetDevNodeRegistryProperty = cfgmgr32.NewProc("CM_Get_DevNode_Registry_PropertyW")
)

const cmDrpHardwareID = 2

func hidInstanceFromPath(path string) (string, bool) {
	trimmed := strings.TrimPrefix(path, `\\?\`)
	if trimmed == path {
		return "", false
	}
	id, _, ok := strings.Cut(trimmed, "#{")
	if !ok {
		return "", false
	}
	id = strings.ToUpper(strings.ReplaceAll(id, "#", `\`))
	if !strings.HasPrefix(id, `HID\VID_054C&PID_09CC`) {
		return "", false
	}
	return id, true
}

func deviceAncestors(instanceID string) []string {
	utf16ID, err := windows.UTF16PtrFromString(instanceID)
	if err != nil {
		return nil
	}
	var node uint32
	r, _, _ := cmLocateDevNode.Call(uintptr(unsafe.Pointer(&node)), uintptr(unsafe.Pointer(utf16ID)), 0)
	if r != 0 {
		return nil
	}
	var out []string
	var buf [512]uint16
	for range 10 {
		var parent uint32
		r, _, _ = cmGetParent.Call(uintptr(unsafe.Pointer(&parent)), uintptr(node), 0)
		if r != 0 {
			break
		}
		r, _, _ = cmGetDeviceID.Call(uintptr(parent), uintptr(unsafe.Pointer(&buf[0])), uintptr(len(buf)), 0)
		if r != 0 {
			break
		}
		pid := strings.ToUpper(windows.UTF16ToString(buf[:]))
		out = append(out, pid)
		if strings.HasPrefix(pid, `ROOT\USB\`) {
			var regType uint32
			var hwBuf [512]uint16
			size := uint32(len(hwBuf) * 2)
			r, _, _ = cmGetDevNodeRegistryProperty.Call(
				uintptr(parent),
				uintptr(cmDrpHardwareID),
				uintptr(unsafe.Pointer(&regType)),
				uintptr(unsafe.Pointer(&hwBuf[0])),
				uintptr(unsafe.Pointer(&size)),
				0,
			)
			if r == 0 && size >= 2 {
				n := int(size / 2)
				if n > len(hwBuf) {
					n = len(hwBuf)
				}
				for start := 0; start < n; {
					end := start
					for end < n && hwBuf[end] != 0 {
						end++
					}
					if end == start {
						break
					}
					out = append(out, strings.ToUpper(windows.UTF16ToString(hwBuf[start:end])))
					start = end + 1
				}
			}
		}
		node = parent
	}
	return out
}

func ancestorsMatchUsbIpSerial(instanceID string, ancestors []string, wantSerial string) bool {
	hasUsbIp := false
	hasSerial := wantSerial == ""
	upperSerial := strings.ToUpper(wantSerial)
	if !hasSerial && strings.Contains(strings.ToUpper(instanceID), upperSerial) {
		hasSerial = true
	}
	for _, pid := range ancestors {
		if strings.Contains(pid, "USBIP") || strings.HasPrefix(pid, `ROOT\USBIP_WIN2`) {
			hasUsbIp = true
		}
		if !hasSerial && strings.Contains(pid, upperSerial) {
			hasSerial = true
		}
	}
	return hasUsbIp && hasSerial
}

func isUsbIpDeviceWithSerial(instanceID string, wantSerial string) bool {
	return ancestorsMatchUsbIpSerial(instanceID, deviceAncestors(instanceID), wantSerial)
}

func snapshotVirtualDS4HidIDs() map[string]struct{} {
	hidGuid := windows.GUID{Data1: 0x4d1e55b2, Data2: 0xf16f, Data3: 0x11cf, Data4: [8]byte{0x88, 0xcb, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30}}
	seen := make(map[string]struct{})
	paths, err := windows.CM_Get_Device_Interface_List("", &hidGuid, 0)
	if err != nil {
		return seen
	}
	for _, p := range paths {
		if id, ok := hidInstanceFromPath(p); ok {
			seen[id] = struct{}{}
		}
	}
	return seen
}

// waitVirtualDS4HidID polls for the newly attached USB/IP DualShock 4 HID instance ID
// matching wantSerial (never confusing Virtual Controller A with another USB/IP DS4).
func waitVirtualDS4HidID(timeout time.Duration, wantSerial string, preExisting map[string]struct{}) (string, error) {
	hidGuid := windows.GUID{Data1: 0x4d1e55b2, Data2: 0xf16f, Data3: 0x11cf, Data4: [8]byte{0x88, 0xcb, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30}}
	deadline := time.Now().Add(timeout)
	for {
		paths, err := windows.CM_Get_Device_Interface_List("", &hidGuid, 0)
		if err == nil {
			for _, p := range paths {
				id, ok := hidInstanceFromPath(p)
				if !ok {
					continue
				}
				if _, existed := preExisting[id]; existed {
					continue
				}
				if isUsbIpDeviceWithSerial(id, wantSerial) {
					return id, nil
				}
			}
		}
		if time.Now().After(deadline) {
			return "", fmt.Errorf("virtual DS4 HID instance (serial=%s) not enumerated within %v", wantSerial, timeout)
		}
		time.Sleep(20 * time.Millisecond)
	}
}
