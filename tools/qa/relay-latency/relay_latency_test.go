//go:build studio && replay && windows

// End-to-end user-space test from the parent's 64-byte pipe through the real
// mapped pump, embedded device stream, USB/IP server and a simulated host.
// There is no physical pad, kernel driver attachment, Steam or game here.
package main

import (
	"bufio"
	"bytes"
	"context"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"io"
	"log/slog"
	"math"
	"net"
	"os"
	"os/exec"
	"sort"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"
	"unsafe"

	"github.com/Alia5/VIIPER/device/dualshock4"
	"github.com/Alia5/VIIPER/embedded"
	"github.com/Alia5/VIIPER/usbip"
)

func mustReplay(t *testing.T, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
}

func replayWorker(t *testing.T) {
	slog.SetDefault(slog.New(slog.NewTextHandler(io.Discard, nil)))
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	_, err := readRawDS4(os.Stdin)
	mustReplay(t, err)
	client, done, port, err := embedded.StartOfflineReplay(ctx)
	mustReplay(t, err)
	bus, err := client.BusCreateCtx(ctx, 0)
	mustReplay(t, err)
	opts := sourceDS4Options()
	stream, info, err := client.AddDeviceAndConnect(ctx, bus.BusID, "dualshock4", opts)
	mustReplay(t, err)
	defer stream.Close()
	send := (sourcePad{model: "dualshock4"}).writer(stream)
	mustReplay(t, send([64]byte{}))
	fmt.Printf("REPLAY %d %d-%s\n", port, bus.BusID, info.DevID)
	var output dualshock4.OutputState
	mustReplay(t, stream.SetReadDeadline(time.Now().Add(5*time.Second)))
	mustReplay(t, binary.Read(stream, binary.LittleEndian, &output))
	mustReplay(t, stream.SetReadDeadline(time.Time{}))
	if output.UpdateFlags != 1 || output.RumbleSmall != 0x3c || output.RumbleLarge != 0x66 {
		t.Fatalf("feedback mismatch: %+v", output)
	}
	lost := make(chan error, 1)
	go func() { _, e := io.Copy(io.Discard, stream); lost <- e }()
	err = pumpSource(ctx, rawPackets(ctx, os.Stdin), lost, send, 500*time.Millisecond, 45*time.Second)
	mustReplay(t, err)
	cancel()
	select {
	case err := <-done:
		mustReplay(t, err)
	case <-time.After(4 * time.Second):
		t.Fatal("worker shutdown stalled")
	}
}

type replayClock struct {
	frequency int64
	now       *syscall.LazyProc
}

func newClock(t *testing.T) replayClock {
	k := syscall.NewLazyDLL("kernel32.dll")
	c := replayClock{now: k.NewProc("QueryPerformanceCounter")}
	if r, _, _ := k.NewProc("QueryPerformanceFrequency").Call(uintptr(unsafe.Pointer(&c.frequency))); r == 0 || c.frequency < 100000 {
		t.Fatal("bad QPC frequency")
	}
	c.tick()
	return c
}

func (c replayClock) tick() int64 {
	var v int64
	if r, _, _ := c.now.Call(uintptr(unsafe.Pointer(&v))); r == 0 {
		panic("QPC unavailable")
	}
	return v
}

func (c replayClock) us(ticks int64) float64 { return float64(ticks) * 1e6 / float64(c.frequency) }

func sampleFrame(n int) [64]byte {
	var b [64]byte
	b[0] = 1
	binary.LittleEndian.PutUint16(b[1:], uint16(n))
	binary.LittleEndian.PutUint16(b[10:], uint16(n*200))
	b[3] = 0x45
	b[4] = 0xef
	b[5] = 8 | byte(((n/8)&1)<<5)
	if n%8 == 3 {
		b[5] |= 0x10
	} // One-sample Square pulse alongside the longer Cross transitions.
	b[6] = byte(n * 11)
	b[7] = byte(n & 3)
	b[8] = byte(n >> 2)
	b[9] = byte(255 - b[8])
	for j := 13; j < 25; j++ {
		b[j] = byte(n*31 + j*7)
	}
	b[35] = 0
	b[39] = 0x80
	copy(b[36:39], []byte{byte(n), 0xa4, 0x0c})
	return b
}

func checkSample(b []byte, n int, duplicate bool) bool {
	want := sampleFrame(n)
	for _, i := range [...]int{0, 1, 2, 3, 4, 5, 6, 8, 9, 25, 35, 36, 37, 38, 39} {
		if b[i] != want[i] {
			return false
		}
	}
	if duplicate && bytes.Equal(b[13:19], make([]byte, 6)) {
		// An idle keepalive preserves the last physical acceleration only.
		return b[7]&3 == want[7] && bytes.Equal(b[19:25], want[19:25])
	}
	if b[7]&3 != want[7] {
		return false
	}
	// A short tap can be emitted ahead of its analog batch. All six axes
	// must match the SAME contiguous window ending at n, including signed
	// rounding. At 200 ticks/sample the bounded window holds at most 15.
	var sum [6]int
	for count := 1; count <= min(15, n); count++ {
		src := sampleFrame(n - count + 1)
		matches := true
		for axis := range sum {
			offset := 13 + 2*axis
			sum[axis] += int(int16(binary.LittleEndian.Uint16(src[offset:])))
			rounded := sum[axis]
			if rounded >= 0 {
				rounded += count / 2
			} else {
				rounded -= count / 2
			}
			if int16(rounded/count) != int16(binary.LittleEndian.Uint16(b[offset:])) {
				matches = false
			}
		}
		if matches {
			return true
		}
	}
	return false
}

type replayResult struct {
	rx        []int64
	duplicate int
	err       error
}

// Queue several requests and unlink two in the middle, before the first
// input sample. Unlink may race a normal completion. Either outcome must
// account for the original request exactly once, in order for live reads.
func checkConcurrentUnlinks(t *testing.T, conn net.Conn) int {
	t.Helper()
	var msg bytes.Buffer
	live := map[uint32]bool{}
	targets := map[uint32]uint32{21: 14, 22: 16}
	for seq := uint32(13); seq <= 18; seq++ {
		x := usbip.CmdSubmit{Basic: usbip.HeaderBasic{Command: usbip.CmdSubmitCode, Seqnum: seq, Dir: usbip.DirIn, Ep: 4}, TransferBufferLen: 64}
		mustReplay(t, x.Write(&msg))
		live[seq] = true
	}
	for _, seq := range []uint32{21, 22} {
		x := usbip.CmdUnlink{Basic: usbip.HeaderBasic{Command: usbip.CmdUnlinkCode, Seqnum: seq}, UnlinkSeqnum: targets[seq]}
		mustReplay(t, x.Write(&msg))
	}
	_, err := conn.Write(msg.Bytes())
	mustReplay(t, err)
	var last uint32
	canceled := 0
	for len(live)+len(targets) > 0 {
		var h [48]byte
		_, err = io.ReadFull(conn, h[:])
		mustReplay(t, err)
		get := binary.BigEndian.Uint32
		seq, status := get(h[4:]), int32(get(h[20:]))
		switch get(h[:]) {
		case usbip.RetUnlinkCode:
			id, ok := targets[seq]
			if !ok || (status != 0 && status != -104) {
				t.Fatalf("unexpected unlink response %x", h)
			}
			if status == -104 {
				if !live[id] {
					t.Fatalf("unlinked an already completed request %d", id)
				}
				delete(live, id)
				canceled++
			}
			delete(targets, seq)
		case usbip.RetSubmitCode:
			if !live[seq] || seq <= last || status != 0 || get(h[24:]) != 64 {
				t.Fatalf("input order after unlink %x", h)
			}
			var reply [64]byte
			_, err = io.ReadFull(conn, reply[:])
			mustReplay(t, err)
			if reply[0] != 1 || reply[5] != 8 {
				t.Fatal("invalid neutral after unlink")
			}
			delete(live, seq)
			last = seq
		default:
			t.Fatalf("unexpected response %x", h)
		}
	}
	if canceled == 0 {
		t.Fatal("no pending unlink was exercised")
	}
	return canceled
}

func receiveReports(conn net.Conn, clock replayClock, r *replayResult, ack chan<- int, period time.Duration, depth uint32) error {
	var packet [48 + 64]byte
	last := 0
	var msg bytes.Buffer
	msg.Grow(48)
	next := time.Now()
	issued := uint32(32)
	for seq := uint32(32); ; seq++ {
		if period > 0 {
			if left := time.Until(next); left > 0 {
				time.Sleep(left)
			}
			// Issue at most one request per simulated host poll slot.
			next = next.Add((time.Since(next)/period + 1) * period)
		}
		for ; issued < seq+depth; issued++ {
			x := usbip.CmdSubmit{Basic: usbip.HeaderBasic{Command: usbip.CmdSubmitCode, Seqnum: issued, Dir: usbip.DirIn, Ep: 4}, TransferBufferLen: 64}
			msg.Reset()
			if err := x.Write(&msg); err != nil {
				return err
			}
			if _, err := conn.Write(msg.Bytes()); err != nil {
				return err
			}
		}
		if _, err := io.ReadFull(conn, packet[:]); err != nil {
			return err
		}
		ts := clock.tick()
		get := binary.BigEndian.Uint32
		if get(packet[:]) != usbip.RetSubmitCode || get(packet[4:]) != seq || get(packet[20:]) != 0 || get(packet[24:]) != 64 {
			return fmt.Errorf("invalid USB/IP response")
		}
		b := packet[48:]
		if b[3] != 0x45 || b[4] != 0xef {
			if last == 0 && b[0] == 1 {
				continue
			}
			return fmt.Errorf("unexpected neutral at %d", last)
		}
		n := int(binary.LittleEndian.Uint16(b[1:]))
		if n < last || n <= 0 || n >= len(r.rx) || !checkSample(b, n, n == last) {
			return fmt.Errorf("wrong report %d after %d (%x)", n, last, b[:43])
		}
		if n == last {
			r.duplicate++
			continue
		}
		r.rx[n] = ts
		last = n
		if ack != nil {
			ack <- n
		}
		if n == len(r.rx)-1 {
			return nil
		}
	}
}

// Check the control path, both reply sizes, and a synthetic feedback packet
// before measuring IN reports. No output leaves this process pair.
func replayProbe(t *testing.T, conn net.Conn) (time.Duration, time.Duration) {
	request := func(seq, dir, ep, size uint32, setup [8]byte, payload []byte) []byte {
		t.Helper()
		x := usbip.CmdSubmit{Basic: usbip.HeaderBasic{Command: usbip.CmdSubmitCode, Seqnum: seq, Dir: dir, Ep: ep}, TransferBufferLen: size, Setup: setup}
		var msg bytes.Buffer
		mustReplay(t, x.Write(&msg))
		msg.Write(payload)
		_, err := conn.Write(msg.Bytes())
		mustReplay(t, err)
		var header [48]byte
		_, err = io.ReadFull(conn, header[:])
		mustReplay(t, err)
		get := binary.BigEndian.Uint32
		if get(header[:]) != usbip.RetSubmitCode || get(header[4:]) != seq || get(header[20:]) != 0 || get(header[24:]) != size {
			t.Fatalf("bad USB/IP probe reply %x", header)
		}
		if dir == usbip.DirOut {
			return nil
		}
		data := make([]byte, size)
		_, err = io.ReadFull(conn, data)
		mustReplay(t, err)
		return data
	}
	initial := request(1, usbip.DirIn, 0, 8, [8]byte{0xA1, 1, 1, 1, 0, 0, 8, 0}, nil)
	if initial[0] != dualshock4.ReportIDInput || initial[1] != 128 || initial[5] != 8 {
		t.Fatalf("unexpected startup report %x", initial)
	}
	descriptor := request(2, usbip.DirIn, 0, 128, [8]byte{0x81, 6, 0, 0x22, 0, 0, 128, 0}, nil)
	if descriptor[0] != 0x05 || descriptor[1] != 1 {
		t.Fatal("unexpected HID report descriptor")
	}
	request(3, usbip.DirOut, 3, 32, [8]byte{}, []byte{0: dualshock4.ReportIDOutput, 1: 1, 4: 0x3c, 5: 0x66, 31: 0})

	short := request(4, usbip.DirIn, 0, 9, [8]byte{0x80, 6, 0, 2, 0, 0, 9, 0}, nil)
	size := binary.LittleEndian.Uint16(short[2:])
	if size < 9 || size > 4096 {
		t.Fatal("invalid configuration length")
	}
	cfg := request(5, usbip.DirIn, 0, uint32(size), [8]byte{0x80, 6, 0, 2, 0, 0, byte(size), byte(size >> 8)}, nil)
	var in, out byte
	for len(cfg) > 0 {
		n := int(cfg[0])
		if n < 2 || n > len(cfg) {
			t.Fatal("invalid configuration field")
		}
		if cfg[1] == 5 && n >= 7 {
			switch cfg[2] {
			case dualshock4.EndpointIn:
				in = cfg[6]
			case dualshock4.EndpointOut:
				out = cfg[6]
			}
		}
		cfg = cfg[n:]
	}
	if (in != 1 && in != 4) || out != 4 {
		t.Fatalf("unexpected intervals IN=%d OUT=%d", in, out)
	}

	// A faster poll must not multiply idle reports. Discard two initial
	// neutral reads, then time five sequential idle completions.
	var since time.Time
	for seq := uint32(6); seq <= 12; seq++ {
		b := request(seq, usbip.DirIn, 4, 64, [8]byte{}, nil)
		if b[0] != dualshock4.ReportIDInput || b[1] != 128 || b[5] != 8 {
			t.Fatalf("idle state %x", b)
		}
		if seq == 7 {
			since = time.Now()
		}
	}
	idle := time.Since(since) / 5
	if idle < 3*time.Millisecond {
		t.Fatalf("unexpected idle cadence %v", idle)
	}
	return time.Duration(in) * time.Millisecond, idle
}

func replayConnect(t *testing.T, line string) net.Conn {
	var port uint16
	var key string
	_, err := fmt.Sscanf(line, "REPLAY %d %s", &port, &key)
	if err != nil || port == 0 || len(key) == 0 || len(key) > 31 {
		t.Fatalf("invalid replay greeting %q", line)
	}
	conn, err := net.DialTimeout("tcp4", fmt.Sprintf("127.0.0.1:%d", port), 2*time.Second)
	mustReplay(t, err)
	t.Cleanup(func() { _ = conn.Close() })
	mustReplay(t, conn.SetDeadline(time.Now().Add(4*time.Second)))
	request := usbip.MgmtHeader{Version: usbip.Version, Command: usbip.OpReqImport}
	mustReplay(t, request.Write(conn))
	var bus [32]byte
	copy(bus[:], key)
	_, err = conn.Write(bus[:])
	mustReplay(t, err)
	var response usbip.MgmtHeader
	mustReplay(t, binary.Read(conn, binary.BigEndian, &response))
	if response.Command != usbip.OpRepImport || response.Status != 0 {
		t.Fatalf("import failed %+v", response)
	}
	var body [312]byte
	_, err = io.ReadFull(conn, body[:])
	mustReplay(t, err)
	if string(body[256:256+len(key)]) != key || binary.BigEndian.Uint32(body[296:]) != 2 || binary.BigEndian.Uint16(body[300:]) != 0x054c || binary.BigEndian.Uint16(body[302:]) != 0x09cc {
		t.Fatal("unexpected DS4 identity")
	}
	return conn
}

type rateCase struct{ rate, begin, end int }

func replayStats(v []float64) map[string]any {
	if len(v) == 0 {
		return nil
	}
	sort.Float64s(v)
	q := func(p float64) float64 { return math.Round(v[int(math.Ceil(float64(len(v))*p))-1]*1000) / 1000 }
	over := func(n float64) int { return len(v) - sort.Search(len(v), func(i int) bool { return v[i] > n }) }
	return map[string]any{
		"samples": len(v), "p50_us": q(.5), "p95_us": q(.95), "p99_us": q(.99),
		"p999_us": q(.999), "max_us": q(1),
		"over_1ms": over(1000), "over_2ms": over(2000), "over_5ms": over(5000),
	}
}

func TestMappedRelayReplay(t *testing.T) {
	if os.Getenv("SISR_QA_REPLAY_CHILD") == "yes" {
		replayWorker(t)
		return
	}
	path := os.Getenv("SISR_QA_REPLAY_RESULT")
	if path == "" {
		t.Skip("set SISR_QA_REPLAY_RESULT through the replay script")
	}
	n, err := strconv.Atoi(os.Getenv("SISR_QA_REPLAY_SAMPLES"))
	mustReplay(t, err)
	if n < 16 || n > 60000 {
		t.Fatal("invalid sample count")
	}
	syncMode := os.Getenv("SISR_QA_REPLAY_WAIT") == "1"
	paced := os.Getenv("SISR_QA_REPLAY_PACED_HOST") == "1"
	depth := 1
	if v := os.Getenv("SISR_QA_REPLAY_READS"); v != "" {
		depth, err = strconv.Atoi(v)
		mustReplay(t, err)
	}
	if depth < 1 || depth > 8 || (paced && depth != 1) {
		t.Fatal("invalid number of in-flight reads")
	}
	const warm = 96
	total := 0
	var jobs []rateCase
	var budget time.Duration
	for _, v := range strings.Split(os.Getenv("SISR_QA_REPLAY_RATES"), ",") {
		hz, e := strconv.Atoi(v)
		if e != nil || hz < 100 || hz > 2000 {
			t.Fatal("bad rate")
		}
		jobs = append(jobs, rateCase{hz, total + warm + 1, total + n + warm})
		total += n + warm
		period := time.Second / time.Duration(hz)
		if syncMode && paced {
			period = max(period, 4*time.Millisecond)
		}
		budget += time.Duration(n+warm) * period
	}
	if total > 65534 {
		t.Fatal("too many samples for the 16-bit frame counter")
	}
	limit := budget*3 + 20*time.Second
	ctx, cancel := context.WithTimeout(context.Background(), limit)
	defer cancel()
	child := exec.CommandContext(ctx, os.Args[0], "-test.run=^TestMappedRelayReplay$", "-test.timeout="+limit.String())
	child.SysProcAttr = &syscall.SysProcAttr{HideWindow: true, CreationFlags: 0x8000000}
	child.Env = append(os.Environ(), "SISR_QA_REPLAY_CHILD=yes")
	child.Stderr = os.Stderr
	in, err := child.StdinPipe()
	mustReplay(t, err)
	defer in.Close()
	out, err := child.StdoutPipe()
	mustReplay(t, err)
	mustReplay(t, child.Start())
	finished := false
	defer func() {
		if !finished {
			cancel()
			_ = child.Wait()
		}
	}()
	var gate [64]byte
	gate[0] = 1
	_, err = in.Write(gate[:])
	mustReplay(t, err)
	greet := bufio.NewReader(out)
	line, err := greet.ReadString('\n')
	if err != nil {
		t.Fatalf("worker exited %v %s", err, line)
	}
	conn := replayConnect(t, line)
	interval, idle := replayProbe(t, conn)
	canceled := 0
	if depth > 1 {
		canceled = checkConcurrentUnlinks(t, conn)
	}
	var poll time.Duration
	if paced {
		poll = interval
	}
	mustReplay(t, conn.SetDeadline(time.Now().Add(limit)))
	qpc := newClock(t)
	tx := make([]int64, total+1)
	r := replayResult{rx: make([]int64, total+1)}
	var ack chan int
	if syncMode {
		ack = make(chan int, 1)
	}
	finishedRx := make(chan struct{})
	go func() {
		r.err = receiveReports(conn, qpc, &r, ack, poll, uint32(depth))
		close(finishedRx)
	}()
	for _, job := range jobs {
		step := time.Second / time.Duration(job.rate)
		due := time.Now()
		for i := job.begin - warm; i <= job.end; i++ {
			if gap := time.Until(due); gap > 0 {
				time.Sleep(gap)
			}
			select {
			case <-finishedRx:
				t.Fatalf("host ended at %d: %v", i, r.err)
			default:
			}
			b := sampleFrame(i)
			tx[i] = qpc.tick()
			size, e := in.Write(b[:])
			if e != nil || size != 64 {
				t.Fatalf("stdin: %v %d", e, size)
			}
			if syncMode {
				select {
				case got := <-ack:
					if got != i {
						t.Fatalf("report %d expected %d", got, i)
					}
				case <-finishedRx:
					if i != total || r.err != nil {
						t.Fatalf("host: %v", r.err)
					}
				case <-ctx.Done():
					t.Fatal("response timeout")
				}
			}
			due = due.Add(step)
			if lag := -time.Until(due); lag > 0 {
				due = due.Add(lag)
			}
		}
	}
	select {
	case <-finishedRx:
		mustReplay(t, r.err)
	case <-time.After(4 * time.Second):
		t.Fatal("missing final report")
	}
	mustReplay(t, in.Close())
	log, err := io.ReadAll(greet)
	mustReplay(t, err)
	err = child.Wait()
	finished = true
	if err != nil {
		t.Fatalf("worker exit: %v %s", err, log)
	}
	stats := []map[string]any{}
	for _, job := range jobs {
		var elapsed, gaps, edges, pulses []float64
		pulseLoss := 0
		missed := 0
		edgeLoss := 0
		longestRun := 0
		run := 0
		for i := job.begin; i <= job.end; i++ {
			gaps = append(gaps, qpc.us(tx[i]-tx[i-1]))
			if r.rx[i] == 0 {
				missed++
				run++
				longestRun = max(longestRun, run)
			} else {
				run = 0
				if tx[i] == 0 || r.rx[i] < tx[i] {
					t.Fatal("invalid QPC timestamp")
				}
				elapsed = append(elapsed, qpc.us(r.rx[i]-tx[i]))
			}
			if i%8 == 3 {
				if r.rx[i] == 0 {
					pulseLoss++
				} else {
					pulses = append(pulses, qpc.us(r.rx[i]-tx[i]))
				}
			}
			// Cross toggles every 8 packets. Was each new button state visible
			// before the next transition? Count a fully coalesced press as lost.
			if i%8 == 0 && i+7 <= job.end {
				j := i
				for j <= i+7 && r.rx[j] == 0 {
					j++
				}
				if j == i+8 {
					edgeLoss++
				} else {
					edges = append(edges, qpc.us(r.rx[j]-tx[i]))
				}
			}
		}
		if len(elapsed) == 0 || len(edges) == 0 {
			t.Fatal("no measured samples")
		}
		data := map[string]any{
			"target_hz": job.rate, "actual_hz": math.Round(float64(n)*1e8/qpc.us(tx[job.end]-tx[job.begin-1])) / 100,
			"sent": n, "coalesced": missed, "max_skipped_run": longestRun,
			"latency": replayStats(elapsed), "input_spacing": replayStats(gaps),
			"transitions": replayStats(edges), "lost_transitions": edgeLoss,
			"one_frame_pulses": replayStats(pulses), "lost_one_frame_pulses": pulseLoss,
		}
		stats = append(stats, data)
		line, _ := json.Marshal(data)
		t.Log(string(line))
	}
	meta := map[string]any{
		"version": 5, "usb_control_and_feedback_verified": true, "pending_reads": depth, "verified_unlinks": canceled,
		"input_interval_us": interval.Microseconds(), "idle_average_us": idle.Microseconds(), "paced_host": paced,
		"window":       "64-byte pipe write -> USB/IP IN response read, simulated host",
		"wait_for_ack": syncMode, "warmup_per_rate": warm,
		"repeated_reports_including_warmup": r.duplicate,
		"qpc_hz":                            qpc.frequency,
		"cpu_ms_worker":                     float64((child.ProcessState.UserTime() + child.ProcessState.SystemTime()).Microseconds()) / 1000,
		"results":                           stats,
	}
	blob, e := json.MarshalIndent(meta, "", "  ")
	mustReplay(t, e)
	result, e := os.OpenFile(path, os.O_EXCL|os.O_CREATE|os.O_WRONLY, 0600)
	mustReplay(t, e)
	_, e = result.Write(blob)
	mustReplay(t, e)
	mustReplay(t, result.Close())
}
