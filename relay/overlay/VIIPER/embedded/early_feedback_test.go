package embedded

import (
	"context"
	"testing"
	"time"

	"github.com/Alia5/VIIPER/device/dualsense"
	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/device/ns2pro"
	"github.com/Alia5/VIIPER/device/xbox360"
	"github.com/Alia5/VIIPER/usbip"
)

// The virtual USB interface can receive output before the control stream opens.
// Hold registration until after the host transfer to reproduce that interleaving.
func TestStudioFeedbackBeforeRegistration(t *testing.T) {
	expected := map[string]byte{"dualshock4": 0, "dualsense": 32, "edge": 32, "xbox360": 24, "ns2pro": 13}
	type result struct {
		kind  string
		motor byte
	}
	received := make(chan result, len(expected)*2)
	ctx := context.Background()
	ds, err := dualshock4.New(nil)
	if err != nil {
		t.Fatal(err)
	}
	// The off packet must supersede the earlier start request even without a callback.
	ds.HandleTransfer(ctx, 3, usbip.DirOut, []byte{5, 1, 0, 0, 4, 5, 0, 0, 0, 0, 0})
	ds.HandleTransfer(ctx, 3, usbip.DirOut, []byte{5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0})
	ds.SetOutputCallback(func(s dualshock4.OutputState) { received <- result{"dualshock4", s.RumbleLarge} })
	for _, kind := range []string{"dualsense", "edge"} {
		makePad := dualsense.New
		if kind == "edge" {
			makePad = dualsense.NewEdge
		}
		pad, err := makePad(nil)
		if err != nil {
			t.Fatal(err)
		}
		packet := make([]byte, 48)
		packet[0], packet[1], packet[4] = 2, 1, 32
		pad.HandleTransfer(ctx, 3, usbip.DirOut, packet)
		pad.SetOutputCallback(func(s dualsense.OutputState) { received <- result{kind, s.RumbleLarge} })
	}
	xbox, err := xbox360.New(nil)
	if err != nil {
		t.Fatal(err)
	}
	xbox.HandleTransfer(ctx, 1, usbip.DirOut, []byte{0, 8, 0, 24, 1, 0, 0, 0})
	xbox.SetRumbleCallback(func(s xbox360.XRumbleState) { received <- result{"xbox360", s.LeftMotor} })
	ns, err := ns2pro.New(nil)
	if err != nil {
		t.Fatal(err)
	}
	packet := make([]byte, ns2pro.OutputReportSize)
	packet[0], packet[1] = ns2pro.ReportIDOutput, 13
	ns.HandleTransfer(ctx, 1, usbip.DirOut, packet)
	clear := ns.SetOutputCallback(func(s ns2pro.OutputState) { received <- result{"ns2pro", s.LeftRumble[0]} })
	defer clear()
	timeout := time.After(750 * time.Millisecond)
	for len(expected) > 0 {
		select {
		case got := <-received:
			want, ok := expected[got.kind]
			if !ok || got.motor != want {
				t.Fatalf("wrong or duplicated feedback: %v, expected %v", got, expected)
			}
			delete(expected, got.kind)
		case <-timeout:
			t.Fatalf("lost early feedback: %v", expected)
		}
	}
}
