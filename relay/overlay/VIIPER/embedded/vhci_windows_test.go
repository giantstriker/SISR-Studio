//go:build windows

package embedded

import (
	"testing"
	"unsafe"
)

func TestVHCILayoutAndMatching(t *testing.T) {
	if got := unsafe.Sizeof(vhciImported{}); got != 1132 {
		t.Fatalf("unexpected vhciImported size: got %d, want 1132", got)
	}
	var r vhciImported
	r.Where.Port = 1
	copy(r.Where.Host[:], "localhost")
	copy(r.Where.Service[:], "3241")
	if !matchesServicePort(r, 3241) {
		t.Fatal("expected localhost:3241 port 1 to match")
	}
	if matchesServicePort(r, 3242) {
		t.Fatal("unexpected match for wrong service port")
	}
	for _, serial := range []string{"gihsrcds4001", "1111C1EA054CD4A1", "c1ea054cd4a1", "a1d44c05eac1"} {
		clear(r.Serial[:])
		copy(r.Serial[:], serial)
		if matchesServicePort(r, 3241) {
			t.Fatalf("protected %q port must never match release", serial)
		}
	}
}
