package dualshock4

import "time"

func (d *DualShock4) studioPacketSize() int {
	if d.mappedSource {
		return 34
	}
	return 31
}
func (d *DualShock4) updateStudioPacket(s *InputState, b []byte) {
	if d.mappedSource && len(b) == 34 {
		d.updateTimed(s, uint16(b[31])|uint16(b[32])<<8, b[33] == 1)
		return
	}
	d.UpdateInputState(s)
}

// Only pending USB samples share an accumulator. Never delay a host read.
// A DS4 tick is 16/3 us. Reject stalls and reset clocks instead of carrying
// old angular displacement through reconnects or a stopped consumer.
const maxTicks = 3000 // 16 ms
type relayMotion struct {
	sum          [6]int64
	weight       int64
	at           time.Time
	tick, period uint16
	valid        bool
}

func (m *relayMotion) add(s *InputState, tick uint16, valid bool, now time.Time) {
	dt := tick - m.tick // wrap is intentional
	if now.Sub(m.at) > 16*time.Millisecond || m.valid != valid || (valid && dt > maxTicks) {
		*m = relayMotion{}
	}
	if valid && m.valid && dt > 0 && dt <= maxTicks {
		if m.period == 0 && m.weight == 188 {
			for i := range m.sum {
				m.sum[i] = m.sum[i] / 188 * int64(dt)
			}
			m.weight = int64(dt)
		}
		m.period = dt
	}
	w := int64(m.period)
	if w == 0 {
		w = 188
	}
	if m.weight+w > maxTicks {
		m.sum = [6]int64{}
		m.weight = 0

	}
	for i, v := range [6]int16{s.GyroX, s.GyroY, s.GyroZ, s.AccelX, s.AccelY, s.AccelZ} {
		m.sum[i] += int64(v) * w
	}
	m.weight += w
	m.tick, m.valid, m.at = tick, valid, now
}

func (m *relayMotion) apply(s *InputState) {
	if m.weight > 0 {
		for i, p := range [6]*int16{&s.GyroX, &s.GyroY, &s.GyroZ, &s.AccelX, &s.AccelY, &s.AccelZ} {
			n := m.sum[i]
			if n < 0 {
				n -= m.weight / 2
			} else {
				n += m.weight / 2
			}
			*p = int16(n / m.weight)
		}
	}
	m.sum = [6]int64{}
	m.weight = 0
}

// Accumulate *intervals*, never an absolute sensor timestamp. Some 1 kHz
// pads advance 200 ticks/report, not 187.5. Periodic wall-clock corrections
// would inject a discontinuity. Idle packets bridge gaps on the host clock.
type relayClock struct {
	last      time.Time
	tick, out uint16
	synced    bool
}

func (c *relayClock) advance(now time.Time, tick uint16, valid bool) uint16 {
	if !c.last.IsZero() {
		elapsed := now.Sub(c.last)
		step := max(int64(1), elapsed.Nanoseconds()*3/16000)
		if delta := tick - c.tick; valid && c.synced && elapsed <= 16*time.Millisecond && delta > 0 && delta <= maxTicks {
			step = int64(delta)
		} else if valid && elapsed > 16*time.Millisecond {
			// A stalled host must not apply the first fresh angular rate
			// retroactively to the entire gap. Resume with one sample.
			step = 188
		}
		c.out += uint16(step)
	}
	c.tick, c.last, c.synced = tick, now, valid
	return c.out
}
