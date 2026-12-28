package ns2pro

import (
	"encoding/binary"
	"testing"
	"time"
)

func TestMotionTimestamps(t *testing.T) {
	d := &NS2Pro{}
	const wrap int64 = 1 << 32
	for _, r := range []struct {
		us       int64
		expected uint32
	}{
		{0, 1}, {0, 2}, {1, 3}, {4000, 4000}, {4000, 4001}, {8000, 8000},
		{wrap - 1, 0xffffffff}, {wrap, 1}, {wrap + 1, 2}, {wrap + 4000, 4000},
		{2 * wrap, 1}, {2*wrap + 1, 2}, {2*wrap + 7000, 7000},
	} {
		if ts := d.nextMotionTime(time.Duration(r.us) * time.Microsecond); ts != r.expected {
			t.Fatalf("time %d us got %d want %d", r.us, ts, r.expected)
		}
	}
}
func TestInactiveMotionHasNoTimestamp(t *testing.T) {
	d, err := New(nil)
	if err != nil {
		t.Fatal(err)
	}
	st := NewInputState()
	st.GyroZ = 600
	d.UpdateInputState(*st)
	report := d.inputReportForID(ReportIDCommon)
	if binary.LittleEndian.Uint32(report[0x2b:]) != 0 || d.lastMotionMicros != 0 || binary.LittleEndian.Uint16(report[0x3b:]) != 0 {
		t.Fatal("inactive motion leaked")
	}
}
