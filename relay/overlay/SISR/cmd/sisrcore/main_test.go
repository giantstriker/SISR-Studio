//go:build studio

package main

import (
	"testing"

	"github.com/Alia5/SISR/cli"
	"github.com/alecthomas/kong"
)

func TestStudioControllerOptions(t *testing.T) {
	for _, mode := range []string{"ns1pro", "ns2pro", "dualshock4", "xbox360", "dualsense", "dualsenseedge"} {
		var c cli.CLI
		parser, err := kong.New(&c, kong.Name("SISR"), kong.Exit(func(int) {}))
		if err != nil {
			t.Fatal(err)
		}
		_, err = parser.Parse([]string{"--default-controller-type=" + mode, "--back-button-passthrough=true", "--touchpad-passthrough=true"})
		if err != nil || c.SISR.DefaultControllerType != mode || !c.SISR.BackButtonPassthrough || !c.SISR.TouchpadPassthrough {
			t.Fatalf("Studio options did not reach SISR for %s: %v", mode, err)
		}
	}
}
