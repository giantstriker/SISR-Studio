package main

import (
	"golang.org/x/sys/windows"
	"os"
	"testing"
)

func testPad() imported {
	r := imported{VID: 0x45e, PID: 0x28e}
	r.Where.Port = 2
	copy(r.Where.Host[:], "localhost")
	copy(r.Where.Service[:], "5699")
	copy(r.Where.Bus[:], "1-2")
	return r
}
func TestMappedPort(t *testing.T) {
	pad := testPad()
	if got, e := matchImport([]imported{pad}, 5699, "1-2"); e != nil || got != pad || !stillOwned([]imported{pad}, pad) {
		t.Fatal(got, e)
	}
	for _, port := range []int32{-2, -1, 0, 256} {
		bad := pad
		bad.Where.Port = port
		if _, e := matchImport([]imported{bad}, 5699, "1-2"); e == nil || stillOwned([]imported{bad}, bad) {
			t.Fatal(port)
		}
	}
	for _, rows := range [][]imported{nil, {pad, pad}} {
		if _, e := matchImport(rows, 5699, "1-2"); e == nil || stillOwned(rows, pad) {
			t.Fatal("missing or ambiguous device")
		}
	}
}
func TestChangedPort(t *testing.T) {
	pad := testPad()
	for _, change := range []func(*imported){
		func(r *imported) { r.Where.Port++ }, func(r *imported) { r.Where.Hash++ },
		func(r *imported) { r.Where.Host[0] = 'x' }, func(r *imported) { r.Where.Bus[0] = '2' },
		func(r *imported) { r.Where.Service[4] = '0' }, func(r *imported) { r.ID++ },
		func(r *imported) { r.VID++ }, func(r *imported) { r.PID++ }, func(r *imported) { r.Serial[0] = 'X' },
	} {
		other := pad
		change(&other)
		if stillOwned([]imported{other}, pad) {
			t.Fatal("detaching changed port")
		}
	}
}
func TestInstalledInventoryReadOnly(t *testing.T) {
	if os.Getenv("SISR_QA_READ_USBIP") != "1" {
		t.Skip("requires local USB/IP")
	}
	h, e := driver()
	if e != nil {
		t.Fatal(e)
	}
	defer windows.CloseHandle(h)
	rows, e := readImports(h)
	if e != nil {
		t.Fatal(e)
	}
	t.Logf("enumerated %d imports", len(rows))
}

func TestIgnoreOnlyBytesAfterNUL(t *testing.T) {
	v := testPad()
	other := v
	other.Where.Bus[5] = 0x33
	other.Where.Host[101] = 0x44
	other.Where.Service[14] = 0x45
	other.Serial[5] = 0x46
	if !stillOwned([]imported{other}, v) {
		t.Fatal("same device rejected")
	}
	other.Where.Service[4] = '1'
	if stillOwned([]imported{other}, v) {
		t.Fatal("service mismatch")
	}
}

func TestAncestorsMatchUsbIpSerial(t *testing.T) {
	hidA := `HID\VID_054C&PID_09CC\8&12345678&0&0000`
	ancA := []string{
		`USB\VID_054C&PID_09CC\1111C1EA054CD4A1`,
		`USB\ROOT_HUB30\5&11111111&0&0`,
		`ROOT\USB\0001`,
		`ROOT\USBIP_WIN2\UDE`,
	}
	if !ancestorsMatchUsbIpSerial(hidA, ancA, sourceDS4Serial) {
		t.Fatal("expected Virtual Controller A to match")
	}
	ancB := []string{
		`USB\VID_054C&PID_09CC\0000VIIPERDS4002`,
		`USB\ROOT_HUB30\5&11111111&0&0`,
		`ROOT\USB\0001`,
		`ROOT\USBIP_WIN2\UDE`,
	}
	if ancestorsMatchUsbIpSerial(hidA, ancB, sourceDS4Serial) {
		t.Fatal("Virtual Controller B must NOT match Virtual Controller A serial")
	}
	ancPhysical := []string{
		`USB\VID_054C&PID_09CC\1111C1EA054CD4A1`,
		`USB\ROOT_HUB30\4&22222222&0&0`,
		`PCI\VEN_8086&DEV_A12F`,
	}
	if ancestorsMatchUsbIpSerial(hidA, ancPhysical, sourceDS4Serial) {
		t.Fatal("physical non-USBIP device must NOT match")
	}
}

func TestHostAlreadyRemovedRelay(t *testing.T) {
	pad := testPad()
	other := pad
	other.Where.Port++
	other.Where.Service[0] = '7'
	if !importGone(nil, pad) || !importGone([]imported{other}, pad) {
		t.Fatal("already removed")
	}
	moved := pad
	moved.Where.Port++
	reused := pad
	reused.ID++
	for _, v := range []imported{pad, moved, reused} {
		if importGone([]imported{v}, pad) {
			t.Fatal("ambiguous import")
		}
	}
	if importGone(nil, imported{}) {
		t.Fatal("invalid claim")
	}
}
