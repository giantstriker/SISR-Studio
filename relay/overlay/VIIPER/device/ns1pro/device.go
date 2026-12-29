// Package ns1pro provides a Nintendo Switch 1 Pro Controller (057E:2009) USB HID device.
package ns1pro

import (
	"context"
	"encoding/binary"
	"encoding/json"
	"errors"
	"log/slog"
	"sync"
	"time"

	"github.com/Alia5/VIIPER/device"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/usb"
	"github.com/Alia5/VIIPER/usb/hid"
	"github.com/Alia5/VIIPER/usbip"
)

const (
	VendorID      = 0x057E
	ProductID     = 0x2009
	DefaultSerial = "VIIPERNS1PRO01"
)

// Standard Nintendo Switch Pro Controller HID report descriptor (64B IN / 64B OUT).
var hidReportDescriptor = []byte{
	0x05, 0x01, // Usage Page (Generic Desktop)
	0x15, 0x00, // Logical Minimum (0)
	0x09, 0x04, // Usage (Joystick)
	0xA1, 0x01, // Collection (Application)
	0x85, 0x30, //   Report ID (0x30)
	0x05, 0x01, //   Usage Page (Generic Desktop)
	0x05, 0x09, //   Usage Page (Button)
	0x19, 0x01, //   Usage Minimum (1)
	0x29, 0x0A, //   Usage Maximum (10)
	0x15, 0x00, //   Logical Minimum (0)
	0x25, 0x01, //   Logical Maximum (1)
	0x75, 0x01, //   Report Size (1)
	0x95, 0x0A, //   Report Count (10)
	0x55, 0x00, //   Unit Exponent (0)
	0x65, 0x00, //   Unit (None)
	0x81, 0x02, //   Input (Data,Var,Abs)
	0x05, 0x09, //   Usage Page (Button)
	0x19, 0x0B, //   Usage Minimum (11)
	0x29, 0x0E, //   Usage Maximum (14)
	0x15, 0x00, //   Logical Minimum (0)
	0x25, 0x01, //   Logical Maximum (1)
	0x75, 0x01, //   Report Size (1)
	0x95, 0x04, //   Report Count (4)
	0x81, 0x02, //   Input (Data,Var,Abs)
	0x75, 0x01, //   Report Size (1)
	0x95, 0x02, //   Report Count (2)
	0x81, 0x03, //   Input (Const,Var,Abs)
	0x0B, 0x01, 0x00, 0x01, 0x00, // Usage (Generic Desktop:Pointer)
	0xA1, 0x00, //   Collection (Physical)
	0x0B, 0x30, 0x00, 0x01, 0x00, //   Usage (X)
	0x0B, 0x31, 0x00, 0x01, 0x00, //   Usage (Y)
	0x0B, 0x32, 0x00, 0x01, 0x00, //   Usage (Z)
	0x0B, 0x35, 0x00, 0x01, 0x00, //   Usage (Rz)
	0x15, 0x00, //     Logical Minimum (0)
	0x27, 0xFF, 0xFF, 0x00, 0x00, // Logical Maximum (65535)
	0x75, 0x10, //     Report Size (16)
	0x95, 0x04, //     Report Count (4)
	0x81, 0x02, //     Input (Data,Var,Abs)
	0xC0,                         //   End Collection
	0x0B, 0x39, 0x00, 0x01, 0x00, // Usage (Hat Switch)
	0x15, 0x00, //   Logical Minimum (0)
	0x25, 0x07, //   Logical Maximum (7)
	0x35, 0x00, //   Physical Minimum (0)
	0x46, 0x3B, 0x01, // Physical Maximum (315)
	0x65, 0x14, //   Unit (Degrees)
	0x75, 0x04, //   Report Size (4)
	0x95, 0x01, //   Report Count (1)
	0x81, 0x02, //   Input (Data,Var,Abs)
	0x05, 0x09, //   Usage Page (Button)
	0x19, 0x0F, //   Usage Minimum (15)
	0x29, 0x12, //   Usage Maximum (18)
	0x15, 0x00, //   Logical Minimum (0)
	0x25, 0x01, //   Logical Maximum (1)
	0x75, 0x01, //   Report Size (1)
	0x95, 0x04, //   Report Count (4)
	0x81, 0x02, //   Input (Data,Var,Abs)
	0x75, 0x08, //   Report Size (8)
	0x95, 0x34, //   Report Count (52)
	0x81, 0x03, //   Input (Const,Var,Abs)
	0x06, 0x00, 0xFF, // Usage Page (Vendor Defined 0xFF00)
	0x85, 0x21, //   Report ID (0x21)
	0x09, 0x01, //   Usage (0x01)
	0x75, 0x08, //   Report Size (8)
	0x95, 0x3F, //   Report Count (63)
	0x81, 0x02, //   Input (Data,Var,Abs)
	0x85, 0x81, //   Report ID (0x81)
	0x09, 0x02, //   Usage (0x02)
	0x75, 0x08, //   Report Size (8)
	0x95, 0x3F, //   Report Count (63)
	0x81, 0x02, //   Input (Data,Var,Abs)
	0x85, 0x01, //   Report ID (0x01)
	0x09, 0x03, //   Usage (0x03)
	0x75, 0x08, //   Report Size (8)
	0x95, 0x3F, //   Report Count (63)
	0x91, 0x82, //   Output (Data,Var,Abs,Vol)
	0x85, 0x10, //   Report ID (0x10)
	0x09, 0x04, //   Usage (0x04)
	0x75, 0x08, //   Report Size (8)
	0x95, 0x3F, //   Report Count (63)
	0x91, 0x82, //   Output (Data,Var,Abs,Vol)
	0x85, 0x80, //   Report ID (0x80)
	0x09, 0x05, //   Usage (0x05)
	0x75, 0x08, //   Report Size (8)
	0x95, 0x3F, //   Report Count (63)
	0x91, 0x82, //   Output (Data,Var,Abs,Vol)
	0xC0, // End Collection
}

func makeDescriptor(serial string) usb.Descriptor {
	if serial == "" {
		serial = DefaultSerial
	}
	return usb.Descriptor{
		Device: usb.DeviceDescriptor{
			BcdUSB:             0x0200,
			BDeviceClass:       0x00,
			BDeviceSubClass:    0x00,
			BDeviceProtocol:    0x00,
			BMaxPacketSize0:    64,
			IDVendor:           VendorID,
			IDProduct:          ProductID,
			BcdDevice:          0x0200,
			IManufacturer:      1,
			IProduct:           2,
			ISerialNumber:      3,
			BNumConfigurations: 1,
			Speed:              2, // USB Full Speed
		},
		Configuration: usb.ConfigurationDescriptor{
			BConfigurationValue: 1,
			IConfiguration:      0,
			BMAttributes:        0xA0,
			BMaxPower:           250,
		},
		Interfaces: []usb.InterfaceConfig{
			{
				Descriptor: usb.InterfaceDescriptor{
					BInterfaceNumber:   0,
					BAlternateSetting:  0,
					BNumEndpoints:      2,
					BInterfaceClass:    0x03, // HID
					BInterfaceSubClass: 0x00,
					BInterfaceProtocol: 0x00,
					IInterface:         0,
				},
				HID: &usb.HIDFunction{
					Descriptor: usb.HIDDescriptor{
						BcdHID:       0x0111,
						BCountryCode: 0,
						Descriptors: []usb.HIDSubDescriptor{
							{Type: usb.ReportDescType},
						},
					},
					ReportDescriptor: hid.ReportDescriptor{Items: []hid.Item{
						hid.UsagePage{Page: hid.UsagePageGenericDesktop},
						hid.LogicalMinimum{Min: 0},
						hid.Usage{Usage: hid.UsageGamePad},
						hid.Collection{Kind: hid.CollectionApplication, Items: []hid.Item{
							hid.ReportID{ID: 0x30},
							hid.UsagePage{Page: hid.UsagePageButton},
							hid.UsageMinimum{Min: 1},
							hid.UsageMaximum{Max: 14},
							hid.LogicalMinimum{Min: 0},
							hid.LogicalMaximum{Max: 1},
							hid.ReportSize{Bits: 1},
							hid.ReportCount{Count: 14},
							hid.Input{Flags: hid.MainData | hid.MainVar | hid.MainAbs},
							hid.ReportSize{Bits: 1},
							hid.ReportCount{Count: 2},
							hid.Input{Flags: hid.MainConst | hid.MainVar | hid.MainAbs},
							hid.UsagePage{Page: hid.UsagePageGenericDesktop},
							hid.Usage{Usage: hid.UsageX},
							hid.Usage{Usage: hid.UsageY},
							hid.Usage{Usage: hid.UsageZ},
							hid.Usage{Usage: hid.UsageRz},
							hid.LogicalMinimum{Min: 0},
							hid.LogicalMaximum{Max: 65535},
							hid.ReportSize{Bits: 16},
							hid.ReportCount{Count: 4},
							hid.Input{Flags: hid.MainData | hid.MainVar | hid.MainAbs},
							hid.ReportSize{Bits: 8},
							hid.ReportCount{Count: 53},
							hid.Input{Flags: hid.MainConst | hid.MainVar | hid.MainAbs},
							hid.UsagePage{Page: 0xFF00},
							hid.ReportID{ID: 0x21},
							hid.Usage{Usage: 0x01},
							hid.ReportSize{Bits: 8},
							hid.ReportCount{Count: 63},
							hid.Input{Flags: hid.MainData | hid.MainVar | hid.MainAbs},
							hid.ReportID{ID: 0x81},
							hid.Usage{Usage: 0x02},
							hid.ReportSize{Bits: 8},
							hid.ReportCount{Count: 63},
							hid.Input{Flags: hid.MainData | hid.MainVar | hid.MainAbs},
							hid.ReportID{ID: 0x01},
							hid.Usage{Usage: 0x03},
							hid.ReportSize{Bits: 8},
							hid.ReportCount{Count: 63},
							hid.Output{Flags: hid.MainData | hid.MainVar | hid.MainAbs},
							hid.ReportID{ID: 0x10},
							hid.Usage{Usage: 0x04},
							hid.ReportSize{Bits: 8},
							hid.ReportCount{Count: 63},
							hid.Output{Flags: hid.MainData | hid.MainVar | hid.MainAbs},
							hid.ReportID{ID: 0x80},
							hid.Usage{Usage: 0x05},
							hid.ReportSize{Bits: 8},
							hid.ReportCount{Count: 63},
							hid.Output{Flags: hid.MainData | hid.MainVar | hid.MainAbs},
						}},
					}},
				},
				Endpoints: []usb.EndpointDescriptor{
					{
						BEndpointAddress: 0x81, // EP 1 IN
						BMAttributes:     0x03, // Interrupt
						WMaxPacketSize:   64,
						BInterval:        8,
					},
					{
						BEndpointAddress: 0x01, // EP 1 OUT
						BMAttributes:     0x03, // Interrupt
						WMaxPacketSize:   64,
						BInterval:        8,
					},
				},
			},
		},
		Strings: map[uint8]string{
			1: "Nintendo Co., Ltd.",
			2: "Pro Controller",
			3: serial,
		},
	}
}

type NS1Pro struct {
	inputCh    chan struct{}
	replyCh    chan []byte
	feedbackCh chan ns2pro.OutputState
	mtx        sync.Mutex
	inputState *ns2pro.InputState
	descriptor usb.Descriptor
	timer      uint8
	lastReport time.Time
	mac        [6]byte
}

func New(o *device.CreateOptions) (*NS1Pro, error) {
	serial := DefaultSerial
	if o != nil && o.DeviceSpecific != "" {
		var options ns2pro.MetaState
		if err := json.Unmarshal([]byte(o.DeviceSpecific), &options); err != nil {
			return nil, err
		}
		if options.SerialNumber == device.StudioRelaySerial {
			serial = options.SerialNumber
		}
	}
	d := &NS1Pro{
		inputCh:    make(chan struct{}, 1),
		replyCh:    make(chan []byte, 16),
		feedbackCh: make(chan ns2pro.OutputState, 8),
		inputState: ns2pro.NewInputState(),
		descriptor: makeDescriptor(serial),
		mac:        [6]byte{0x98, 0xB6, 0xE9, 0x05, 0x7E, 0x09},
	}
	if serial == device.StudioRelaySerial {
		d.mac = [6]byte{0xc1, 0xea, 0x05, 0x4c, 0xd4, 0xa1}
	}
	if o != nil {
		if o.IDVendor != nil {
			d.descriptor.Device.IDVendor = *o.IDVendor
		}
		if o.IDProduct != nil {
			d.descriptor.Device.IDProduct = *o.IDProduct
		}
	}
	d.inputCh <- struct{}{}
	slog.Info("NS1Pro (Switch 1 Pro 057E:2009) device instantiated")
	return d, nil
}

func (d *NS1Pro) UpdateInputState(state *ns2pro.InputState) {
	if state == nil {
		return
	}
	d.mtx.Lock()
	unchanged := d.inputState != nil && *state == *d.inputState && !d.lastReport.IsZero() && time.Since(d.lastReport) < 8*time.Millisecond
	cp := *state
	d.inputState = &cp
	d.mtx.Unlock()
	if unchanged {
		return
	}
	select {
	case d.inputCh <- struct{}{}:
	default:
	}
}

func (d *NS1Pro) GetDescriptor() *usb.Descriptor { return &d.descriptor }

func (d *NS1Pro) GetDeviceSpecificArgs() map[string]any { return map[string]any{} }

func (d *NS1Pro) enqueueReply(pkt []byte) {
	select {
	case d.replyCh <- pkt:
	default:
	}
}

func (d *NS1Pro) buildInputReport(reportID byte) []byte {
	d.mtx.Lock()
	if reportID == 0x30 {
		d.lastReport = time.Now()
	}
	is := *d.inputState
	d.timer = (d.timer + 1) & 0xFF
	t := d.timer
	d.mtx.Unlock()

	buf := make([]byte, 64)
	buf[0] = reportID
	buf[1] = t
	buf[2] = 0x91 // USB powered + full battery

	// Map ns2pro button mask to Switch 1 Pro 3-byte button layout:
	// Byte 3 (Right): bit0=Y, bit1=X, bit2=B, bit3=A, bit4=SR, bit5=SL, bit6=R, bit7=ZR
	// Byte 4 (Shared): bit0=Minus, bit1=Plus, bit2=RStick, bit3=LStick, bit4=Home, bit5=Capture
	// Byte 5 (Left): bit0=Down, bit1=Up, bit2=Right, bit3=Left, bit4=SR, bit5=SL, bit6=L, bit7=ZL
	var b3, b4, b5 byte
	if is.Buttons&ns2pro.ButtonY != 0 {
		b3 |= 0x01
	}
	if is.Buttons&ns2pro.ButtonX != 0 {
		b3 |= 0x02
	}
	if is.Buttons&ns2pro.ButtonB != 0 {
		b3 |= 0x04
	}
	if is.Buttons&ns2pro.ButtonA != 0 {
		b3 |= 0x08
	}
	if is.Buttons&ns2pro.ButtonR != 0 {
		b3 |= 0x40
	}
	if is.Buttons&ns2pro.ButtonZR != 0 {
		b3 |= 0x80
	}
	if is.Buttons&ns2pro.ButtonMinus != 0 {
		b4 |= 0x01
	}
	if is.Buttons&ns2pro.ButtonPlus != 0 {
		b4 |= 0x02
	}
	if is.Buttons&ns2pro.ButtonRightStick != 0 {
		b4 |= 0x04
	}
	if is.Buttons&ns2pro.ButtonLeftStick != 0 {
		b4 |= 0x08
	}
	if is.Buttons&ns2pro.ButtonHome != 0 {
		b4 |= 0x10
	}
	if is.Buttons&ns2pro.ButtonCapture != 0 {
		b4 |= 0x20
	}
	if is.Buttons&ns2pro.ButtonDown != 0 {
		b5 |= 0x01
	}
	if is.Buttons&ns2pro.ButtonUp != 0 {
		b5 |= 0x02
	}
	if is.Buttons&ns2pro.ButtonRight != 0 {
		b5 |= 0x04
	}
	if is.Buttons&ns2pro.ButtonLeft != 0 {
		b5 |= 0x08
	}
	if is.Buttons&ns2pro.ButtonL != 0 {
		b5 |= 0x40
	}
	if is.Buttons&ns2pro.ButtonZL != 0 {
		b5 |= 0x80
	}
	buf[3], buf[4], buf[5] = b3, b4, b5

	// Pack 12-bit sticks (LX, LY, RX, RY in 0..4095)
	lx, ly := is.LX&0x0FFF, is.LY&0x0FFF
	rx, ry := is.RX&0x0FFF, is.RY&0x0FFF
	buf[6] = byte(lx & 0xFF)
	buf[7] = byte((lx>>8)&0x0F) | byte((ly&0x0F)<<4)
	buf[8] = byte((ly >> 4) & 0xFF)
	buf[9] = byte(rx & 0xFF)
	buf[10] = byte((rx>>8)&0x0F) | byte((ry&0x0F)<<4)
	buf[11] = byte((ry >> 4) & 0xFF)

	// 3x IMU samples (12 bytes each: AccelX/Y/Z, GyroX/Y/Z)
	for i := 0; i < 3; i++ {
		off := 13 + i*12
		binary.LittleEndian.PutUint16(buf[off+0:], uint16(is.AccelX))
		binary.LittleEndian.PutUint16(buf[off+2:], uint16(is.AccelY))
		binary.LittleEndian.PutUint16(buf[off+4:], uint16(is.AccelZ))
		binary.LittleEndian.PutUint16(buf[off+6:], uint16(is.GyroX))
		binary.LittleEndian.PutUint16(buf[off+8:], uint16(is.GyroY))
		binary.LittleEndian.PutUint16(buf[off+10:], uint16(is.GyroZ))
	}
	return buf
}

func (d *NS1Pro) FeedbackCh() <-chan ns2pro.OutputState { return d.feedbackCh }

func (d *NS1Pro) emitRumble(out []byte) {
	if len(out) < 10 {
		return
	}
	var fb ns2pro.OutputState
	fb.Flags = 0x01
	copy(fb.LeftRumble[:4], out[2:6])
	copy(fb.RightRumble[:4], out[6:10])
	select {
	case d.feedbackCh <- fb:
	default:
		select {
		case <-d.feedbackCh:
		default:
		}
		select {
		case d.feedbackCh <- fb:
		default:
		}
	}
}

func (d *NS1Pro) handleOut(out []byte) {
	if len(out) < 2 {
		return
	}
	switch out[0] {
	case 0x10: // Rumble only
		d.emitRumble(out)
	case 0x80: // USB handshake commands
		reply := make([]byte, 64)
		reply[0] = 0x81
		reply[1] = out[1]
		if out[1] == 0x01 {
			reply[3] = 0x03 // Pro Controller
			for i := 0; i < 6; i++ {
				reply[4+i] = d.mac[5-i]
			}
		}
		d.enqueueReply(reply)
	case 0x01: // Subcommand (+ rumble bytes 2..10)
		d.emitRumble(out)
		if len(out) < 11 {
			return
		}
		sub := out[10]
		reply := d.buildInputReport(0x21)
		reply[13] = 0x80 // ACK
		reply[14] = sub
		switch sub {
		case 0x02: // Request Device Info
			reply[13] = 0x82
			reply[15] = 0x03 // Firmware major
			reply[16] = 0x48 // Firmware minor
			reply[17] = 0x03 // Pro Controller
			reply[18] = 0x02
			copy(reply[19:25], d.mac[:])
			reply[25] = 0x01
			reply[26] = 0x01 // Use SPI colors
		case 0x10: // SPI Flash Read
			if len(out) >= 16 {
				reply[13] = 0x90
				addr := binary.LittleEndian.Uint32(out[11:15])
				size := int(out[15])
				if size > 29 {
					size = 29
				}
				copy(reply[15:20], out[11:16])
				fillSPI(addr, reply[20:20+size])
			}
		case 0x03, 0x30, 0x40, 0x48:
			reply[13] = 0x80
		}
		d.enqueueReply(reply)
	}
}

func fillSPI(addr uint32, dst []byte) {
	// Default factory neutral calibration for Switch Pro
	for i := range dst {
		dst[i] = 0xFF
	}
	switch {
	case addr == 0x603D && len(dst) >= 18:
		// Left stick (9B): XmaxAbove=0x600, YmaxAbove=0x600, Xcenter=0x800, Ycenter=0x800, XminBelow=0x600, YminBelow=0x600
		cal := []byte{
			0x00, 0x06, 0x60, 0x00, 0x08, 0x80, 0x00, 0x06, 0x60,
			0x00, 0x08, 0x80, 0x00, 0x06, 0x60, 0x00, 0x06, 0x60,
		}
		copy(dst, cal)
	case addr == 0x6020 && len(dst) >= 24:
		// IMU factory calibration (zeros for offsets, 0x4000 / 0x343B standard scales)
		for i := range dst {
			dst[i] = 0x00
		}
		binary.LittleEndian.PutUint16(dst[6:], 0x4000)
		binary.LittleEndian.PutUint16(dst[8:], 0x4000)
		binary.LittleEndian.PutUint16(dst[10:], 0x4000)
		binary.LittleEndian.PutUint16(dst[18:], 0x343B)
		binary.LittleEndian.PutUint16(dst[20:], 0x343B)
		binary.LittleEndian.PutUint16(dst[22:], 0x343B)
	case addr == 0x6050 && len(dst) >= 12:
		// Dark grey body + light grey buttons + dark grips
		copy(dst, []byte{0x32, 0x32, 0x32, 0xFF, 0xFF, 0xFF, 0x2D, 0x2D, 0x2D, 0x2D, 0x2D, 0x2D})
	}
}

func (d *NS1Pro) HandleTransfer(ctx context.Context, ep uint32, dir uint32, out []byte) []byte {
	if dir == usbip.DirOut && ep == 1 {
		d.handleOut(out)
		return nil
	}
	if dir == usbip.DirIn && ep == 1 {
		select {
		case pkt := <-d.replyCh:
			return pkt
		default:
		}
		select {
		case pkt := <-d.replyCh:
			return pkt
		case <-d.inputCh:
			const minInterval = 1 * time.Millisecond
			d.mtx.Lock()
			lastReport := d.lastReport
			d.mtx.Unlock()
			if !lastReport.IsZero() {
				if wait := minInterval - time.Since(lastReport); wait > 0 {
					t := time.NewTimer(wait)
					select {
					case <-ctx.Done():
						t.Stop()
						return nil
					case <-t.C:
					}
				}
			}
			return d.buildInputReport(0x30)
		case <-ctx.Done():
			if errors.Is(ctx.Err(), context.DeadlineExceeded) {
				return d.buildInputReport(0x30)
			}
			return nil
		}
	}
	return nil
}

func (d *NS1Pro) HandleControl(bmRequestType, bRequest uint8, wValue, wIndex, wLength uint16, data []byte) ([]byte, bool) {
	// Standard GET_DESCRIPTOR for HID Report Descriptor (0x22)
	if bmRequestType == 0x81 && bRequest == 0x06 && (wValue>>8) == 0x22 {
		b := hidReportDescriptor
		if int(wLength) < len(b) {
			b = b[:wLength]
		}
		return b, true
	}
	// HID SET_IDLE (0x0A) / SET_PROTOCOL (0x0B)
	if bmRequestType == 0x21 && (bRequest == 0x0A || bRequest == 0x0B) {
		return nil, true
	}
	return nil, false
}
