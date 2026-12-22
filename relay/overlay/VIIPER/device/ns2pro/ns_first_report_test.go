//go:build studio

package ns2pro

import (
	"context"
	"testing"
	"time"

	"github.com/Alia5/VIIPER/usbip"
)

// A plain HID reader does not send Nintendo USB setup commands. The host
// must still be able to pause reports and choose the other report format.
func TestStudioFirstReport(t *testing.T) {
	dev, err := New(nil)
	if err != nil {
		t.Fatal(err)
	}
	read := func() []byte {
		ctx, cancel := context.WithTimeout(context.Background(), 25*time.Millisecond)
		defer cancel()
		return dev.HandleTransfer(ctx, 1, usbip.DirIn, nil)
	}
	if b := read(); len(b) != InputReportSize || b[0] != ReportIDPro {
		t.Fatalf("initial report %x", b)
	}
	cmd := enableReportsCommand()
	cmd[3], cmd[8] = subUSBEnableReports, 0
	dev.HandleTransfer(context.Background(), 2, usbip.DirOut, cmd)
	dev.UpdateInputState(InputState{Buttons: ButtonA})
	if b := read(); len(b) != 0 {
		t.Fatal("host disabled reporting")
	}
	dev.HandleTransfer(context.Background(), 2, usbip.DirOut, selectReportCommand(ReportIDCommon))
	dev.HandleTransfer(context.Background(), 2, usbip.DirOut, enableReportsCommand())
	dev.UpdateInputState(InputState{Buttons: ButtonB})
	if b := read(); len(b) != InputReportSize || b[0] != ReportIDCommon {
		t.Fatalf("resumed report %x", b)
	}
}
