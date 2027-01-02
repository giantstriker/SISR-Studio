// Command sisrcore builds SISR (with VIIPER in-process) as a C shared library for SISR Studio.
//
//	go build -buildmode=c-shared -tags studio -o sisrcore.dll ./cmd/sisrcore
package main

/*
#include <stdlib.h>
#include <stdint.h>
typedef int (*studio_source_check)(const char*);
static inline int verify_source(studio_source_check check, const char* path) {
    return check(path);
}
*/
import "C"

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"log/slog"
	"os"
	"path/filepath"
	"sync"
	"unsafe"

	"github.com/alecthomas/kong"

	"github.com/Alia5/SISR/cli"
	sisrcmd "github.com/Alia5/SISR/cli/cmd/sisr"
	"github.com/Alia5/SISR/helper"
	"github.com/Alia5/SISR/input"
	"github.com/Alia5/SISR/logging"
	"github.com/Alia5/SISR/meta"
)

var (
	mu      sync.Mutex
	cancel  context.CancelFunc
	session context.Context
)

// SisrRunWithSourceCheck requires a live verifier from the Rust host.
// args is a UTF-8 JSON array of SISR command-line arguments. Returns 0 on success.
//
//export SisrRunWithSourceCheck
func SisrRunWithSourceCheck(args *C.char, check C.studio_source_check) C.int {
	if args == nil || check == nil {
		return 2
	}
	var argv []string
	if err := json.Unmarshal([]byte(C.GoString(args)), &argv); err != nil {
		fmt.Fprintln(os.Stderr, "sisrcore: invalid argument list:", err)
		return 2
	}

	mu.Lock()
	if session != nil {
		mu.Unlock()
		return 3
	}
	ctx, stop := context.WithCancel(context.Background())
	cancel = stop
	session = ctx
	mu.Unlock()
	defer func() {
		// A switch waiting on the shared SDL request queue must observe
		// cancellation before another session can acquire it.
		stop()
		sisrcmd.BaseContext = context.Background()
		mu.Lock()
		cancel = nil
		session = nil
		mu.Unlock()
	}()
	sisrcmd.BaseContext = input.WithSourceCheck(ctx, func(path string) bool {
		if ctx.Err() != nil || path == "" {
			return false
		}
		p := C.CString(path)
		defer C.free(unsafe.Pointer(p))
		return C.verify_source(check, p) == 1
	})

	var c cli.CLI
	parser, err := kong.New(&c,
		kong.Name("SISR"),
		kong.Description(meta.Description()),
		kong.Exit(func(int) {}),
	)
	if err != nil {
		fmt.Fprintln(os.Stderr, "sisrcore:", err)
		return 2
	}
	kctx, err := parser.Parse(argv)
	if err != nil {
		fmt.Fprintln(os.Stderr, "sisrcore:", err)
		return 2
	}

	if c.Config.Log.File == "" {
		if dir, err := helper.GetDataDir(); err == nil {
			c.Config.Log.File = filepath.Join(dir, "SISR.log")
		}
	}
	if c.Config.Log.File != "" {
		_ = os.MkdirAll(filepath.Dir(c.Config.Log.File), 0o755)
	}
	_, closeFiles, err := logging.SetupLogger(c.Config.Log.Level, c.Config.Log.File)
	if err != nil {
		fmt.Fprintln(os.Stderr, "sisrcore: failed to setup logger:", err)
		return 2
	}
	defer func() {
		for _, f := range closeFiles {
			_ = f.Close()
		}
	}()

	kctx.Bind(c.Config)
	err = kctx.Run()
	code := relayResult(ctx, err)
	if code != 0 {
		slog.Error("Controller relay exited", "error", err, "cancelled", ctx.Err() != nil)
		fmt.Fprintln(os.Stderr, "sisrcore:", err)
	}
	return C.int(code)
}

// Preserve 1 for session errors, 2 for arguments and 3 for an occupied
// session. 4 distinguishes a failed release even after the host sent Stop.
func relayResult(ctx context.Context, err error) int {
	switch {
	case err == nil:
		return 0
	case errors.Is(err, input.ErrOutputRelease):
		return 4
	case ctx.Err() != nil && onlyCanceled(err):
		return 0
	default:
		return 1
	}
}

// Kong and the shutdown path can return joined errors. A concurrent cancel
// must never turn a separate input or shutdown failure into success.
func onlyCanceled(err error) bool {
	if joined, ok := err.(interface{ Unwrap() []error }); ok {
		errs := joined.Unwrap()
		for _, inner := range errs {
			if !onlyCanceled(inner) {
				return false
			}
		}
		return len(errs) != 0
	}
	if inner := errors.Unwrap(err); inner != nil {
		return onlyCanceled(inner)
	}
	return errors.Is(err, context.Canceled)
}

// SisrStop asks a running relay to shut down (same as SISR's quit).
//
//export SisrStop
func SisrStop() {
	mu.Lock()
	// Claim this session's stop once. The session itself remains occupied
	// until SDL and USB have finished shutting down.
	stop := cancel
	cancel = nil
	mu.Unlock()
	if stop != nil {
		stop()
		slog.Info("Host requested output stop")
	}
}

//export SisrOutputStage
func SisrOutputStage() C.int { return C.int(sisrcmd.OutputStage()) }

// StudioRumble returns sequence:48 | weak:8 | strong:8. Zero means no live
// feedback. A normal stop frame retains its own nonzero sequence number.
//
//export StudioRumble
func StudioRumble() C.uint64_t {
	mu.Lock()
	defer mu.Unlock()
	if cancel == nil || session == nil || session.Err() != nil {
		return 0
	}
	return C.uint64_t(sisrcmd.RumblePacket())
}

// StudioEffects copies the current device's complete advanced feedback frame.
// Clear a valid destination even when output stops or the device changes.
//
//export StudioEffects
func StudioEffects(dst *C.uint8_t, capacity C.int) C.int {
	if dst == nil || capacity < 32 {
		return 0
	}
	mu.Lock()
	defer mu.Unlock()
	out := unsafe.Slice((*byte)(unsafe.Pointer(dst)), 32)
	if cancel == nil || session == nil || session.Err() != nil {
		clear(out)
		return 0
	}
	packet := sisrcmd.EffectsPacket()
	copy(out, packet[:])
	if packet == [32]byte{} {
		return 0
	}
	return 1
}

//export StudioCompletedWrites
func StudioCompletedWrites() C.uint64_t { return C.uint64_t(sisrcmd.CompletedWrites()) }

// StudioReadOutput snapshots the live, successfully written controller reports.
// Only the returned byte count is valid. The caller owns all memory.
//
//export StudioReadOutput
func StudioReadOutput(dst *C.uint8_t, capacity C.int, cursor C.uint64_t) C.int {
	if dst == nil || capacity < sisrcmd.OutputBufferSize {
		return 0
	}
	mu.Lock()
	defer mu.Unlock()
	if cancel == nil || session == nil || session.Err() != nil {
		return 0
	}
	out := unsafe.Slice((*byte)(unsafe.Pointer(dst)), sisrcmd.OutputBufferSize)
	return C.int(sisrcmd.ReadOutput(out, uint64(cursor)))
}

//export StudioGordonMotion
func StudioGordonMotion(a, b, c C.uint32_t) {
	sisrcmd.PostGordonMotion(uint32(a), uint32(b), uint32(c))
}

//export StudioMenuRelease
func StudioMenuRelease(cursor C.uint64_t, key C.uint32_t) {
	sisrcmd.MenuRelease(uint64(cursor), uint32(key))
}

//export StudioBridgePaddles
func StudioBridgePaddles(epoch C.uint64_t, keys C.uint8_t) C.int {
	if epoch == 0 || keys > 15 {
		return 0
	}
	mu.Lock()
	defer mu.Unlock()
	if cancel != nil && session != nil && session.Err() == nil && sisrcmd.PostBridgePaddles(uint64(epoch), uint8(keys)) {
		return 1
	}
	return 0
}

//export SisrOutputActive
func SisrOutputActive() C.int {
	if sisrcmd.OutputActive() {
		return 1
	}
	return 0
}

//export SisrSwitchOutput
func SisrSwitchOutput(mode *C.char) C.int {
	if mode == nil {
		return -1
	}
	mu.Lock()
	ctx := session
	if cancel == nil {
		ctx = nil
	}
	mu.Unlock()
	return C.int(sisrcmd.SwitchOutputContext(ctx, C.GoString(mode)))
}

// SisrSnapshot writes UTF-8 JSON to caller-owned memory. Zero means offline.
//
//export SisrSnapshot
func SisrSnapshot(dst *C.char, capacity C.int) C.int {
	data := sisrcmd.StudioSnapshot()
	if len(data) == 0 {
		return 0
	}
	if dst == nil || int(capacity) < len(data) {
		return -C.int(len(data))
	}
	copy(unsafe.Slice((*byte)(unsafe.Pointer(dst)), len(data)), data)
	return C.int(len(data))
}

func main() {}
