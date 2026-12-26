package sisr

import (
	"context"
	"errors"
	"fmt"
	"log/slog"
	"os"
	"os/signal"
	"path/filepath"
	"runtime"
	"sync"
	"syscall"
	"time"

	"github.com/Alia5/SISR/cefpayloads"
	"github.com/Alia5/SISR/cmd"
	"github.com/Alia5/SISR/config"
	"github.com/Alia5/SISR/event"
	"github.com/Alia5/SISR/helper"
	"github.com/Alia5/SISR/input"
	"github.com/Alia5/SISR/input/steaminputbindings"
	"github.com/Alia5/SISR/sdl"
	"github.com/Alia5/SISR/sdl/extras"
	"github.com/Alia5/SISR/steam"
	"github.com/Alia5/SISR/tray"
	"github.com/Alia5/SISR/update"
	"github.com/Alia5/SISR/webview"
)

type SISR struct {
	config.AutoUpdate          `embed:""`
	config.RunMisc             `embed:""`
	config.ControllerEmulation `embed:""`
	config.KbMEmuation         `embed:""`
	config.API                 `embed:"" prefix:"api."`
	config.Viiper              `embed:"" prefix:"viiper."`
	config.Window              `embed:"" prefix:"window."`
	config.Steam               `embed:"" prefix:"steam."`

	//
	lastRenderTime      time.Time
	targetFrameDuration time.Duration
}

// The Rust caller can use a different native thread for each start. SDL's
// joystick event subsystem must always be pumped on its initializing thread.
type relaySDL struct {
	joystick bool
}

var relayThread = sync.OnceValue(func() chan func(*relaySDL) {
	work := make(chan func(*relaySDL))
	go func() {
		runtime.LockOSThread()
		var state relaySDL
		for run := range work {
			run(&state)
		}
	}()
	return work
})

func onRelayThread(run func(*relaySDL) error) error {
	result := make(chan error, 1)
	relayThread() <- func(state *relaySDL) { result <- run(state) }
	return <-result
}

// SDL 3 clears its Steam slot table on joystick shutdown without resetting its
// static SteamVirtualGamepadInfo file timestamp. When restarting a session after
// relayThread was parked (e.g. live GIH <-> HidHide <-> None switches where
// Virtual Controller A detaches and re-attaches at the same HID path without
// WM_DEVICECHANGE pumping), cycle InitFlagJoystick and bump SteamVirtualGamepadInfo
// so SDL3 performs a fresh Windows HID + Steam slot enumeration every session.
func (state *relaySDL) ensureJoystick(quit func(), bump func(time.Time), init func() error) error {
	if state.joystick {
		quit()
		state.joystick = false
		bump(time.Now())
	}
	if err := init(); err != nil {
		return err
	}
	state.joystick = true
	return nil
}

func (s *SISR) Run(_ config.Global) error {
	defer feedbackOwner.Store(nil)
	defer outputActive.Store(false)
	defer outputStage.Store(0)
	if s.NoSteam || input.SourceCheck(BaseContext) == nil {
		return fmt.Errorf("Studio requires Steam and verified gamepad input")
	}
	return onRelayThread(s.runSession)
}

func (s *SISR) runSession(state *relaySDL) (result error) {
	ctx, stop := signal.NotifyContext(
		BaseContext,
		os.Interrupt, syscall.SIGTERM,
	)
	defer stop()
	if err := ctx.Err(); err != nil {
		// Do not reset a Steam mapping for a session we never entered.
		return err
	}
	defer s.cleanup(&s.Steam)

	if s.MaxFPS == 0 {
		s.targetFrameDuration = 0
	} else {
		s.targetFrameDuration = time.Second / 60
	}

	SetSDLHintEnv()
	SetSDLHints()
	s.checkInitialLaunch()

	launchedViaSteam, launchedInGameMode := steam.LaunchedViaSteam()
	_ = launchedInGameMode

	if !launchedViaSteam {
		slog.Info("Not launched via Steam, setting env...")
		err := steam.SetMarkerEnv(s.Steam.InstallDir, s.Steam.UserID) //nolint:staticcheck
		if err != nil {
			slog.Error("Failed to set Steam marker environment", "error", err)
		}
		slog.Info("Loading overlay...")
		err = steam.LoadOverlay(s.Steam.InstallDir) //nolint:staticcheck
		if err != nil {
			slog.Error("Failed to load Steam overlay", "error", err)
		}
	} else {
		slog.Info("Launched via Steam")
	}

	window, renderer, wv, err := s.createWindow(&s.Window)
	if err != nil {
		return err
	}
	defer func() {
		wv.Destroy()
		renderer.Destroy()
		window.Destroy()
		sdl.QuitSubSystem(sdl.InitFlagVideo)
	}()

	UnhookSteamHid()
	if state.joystick {
		// Drain stale removal and window events before SDL re-enumerates
		// currently connected gamepads and builds a fresh verified store.
		for {
			if err := ctx.Err(); err != nil {
				return err
			}
			if _, ok := sdl.PollEvent(); !ok {
				break
			}
		}
	}
	if err := state.ensureJoystick(
		func() { sdl.QuitSubSystem(sdl.InitFlagJoystick) },
		input.BumpSteamVirtualGamepadInfo,
		sdl.InitJoystickSubSystem,
	); err != nil {
		return fmt.Errorf("initialize SDL joystick discovery: %w", err)
	}
	err = sdl.InitSubSystem(sdl.InitFlagGamepad)
	if err != nil {
		slog.Error("Failed to initialize SDL Gamepad subsystem", "error", err)
		return err
	}
	defer sdl.QuitSubSystem(sdl.InitFlagGamepad)
	err = sdl.InitSubSystem(sdl.InitFlagSensor)
	if err != nil {
		slog.Error("Failed to initialize SDL Sensor subsystem", "error", err)
		return err
	}
	defer sdl.QuitSubSystem(sdl.InitFlagSensor)
	err = sdl.InitSubSystem(sdl.InitFlagHaptic)
	if err != nil {
		// Haptic (DirectInput force feedback) is optional; gamepad rumble uses SDL's gamepad API.
		// SISR Studio: do not abort the whole engine when it fails to initialize.
		slog.Warn("Failed to initialize SDL Haptic subsystem; continuing without it", "error", err)
	} else {
		defer sdl.QuitSubSystem(sdl.InitFlagHaptic)
	}

	trayNotifyCh := make(chan any, 10)
	winDispatcher := cmd.NewWindowDispatcher[any]()

	bindingEnforcer := steaminputbindings.NewEnforcer(s.NoSteam)
	eventRouter := event.NewRouter()
	deviceStore, deviceStoreClose, err := input.NewDeviceStore(input.SourceCheck(ctx), s.GyroPassthrough)
	if err != nil {
		slog.Error("Failed to initialite DeviceStore", "error", err)
	}
	defer deviceStoreClose()
	viiperBridge, err := input.NewViiperBridge(ctx, deviceStore, &s.Viiper)
	if err != nil {
		return fmt.Errorf("start controller output: %w", err)
	}
	defer func() {
		stop()
		if err := viiperBridge.WaitForShutdown(); err != nil {
			slog.Error("VIIPER shutdown failed", "error", err)
			result = errors.Join(result, err)
		}
	}()
	if s.KeyboardMouseEmulation && viiperBridge.IsLoopbackAddress() {
		slog.Warn("Keyboard/mouse emulation requires non-loopback VIIPER address; disabling", "viiperAddress", viiperBridge.ResolvedAddressAndPort())
		s.KeyboardMouseEmulation = false
	}
	updateChecker := update.NewChecker(
		s.UpdateNotify,
		func() {
			winDispatcher.Schedule(func(w *sdl.Window, wv webview.WebView) any {
				slog.Debug("UpdateNotify: Showing Window + WebView")
				w.ShowWindow()
				err := extras.SetCursorHitTest(w, true)
				if err != nil {
					slog.Error("Failed setting window cursor hittest", "error", err)
				}
				wv.Eval("window.invalidateAll();")
				winDispatcher.Schedule(func(w *sdl.Window, wv webview.WebView) any {
					wv.SetVisible(true)
					return nil
				})
				return nil
			})
		},
		func(version string) {
			slog.Debug("Notifying tray about update availability", "version", version)
			trayNotifyCh <- &tray.UpdateAvailableNotification{
				Version: version,
			}
		},
	)

	cmdCtx := &cmd.SISRContext{
		SingleOutput:     !webview.HasUI,
		WindowDispatcher: winDispatcher,
		DeviceStore:      deviceStore,
		ViiperBridge:     viiperBridge,
		BindingEnforcer:  bindingEnforcer,
		QuitFn:           stop,
		UpdateChecker:    updateChecker,
		Config: &cmd.SessionConfig{
			AutoUpdate:          &s.AutoUpdate,
			RunMisc:             &s.RunMisc,
			ControllerEmulation: &s.ControllerEmulation,
			KbMEmuation:         &s.KbMEmuation,
			Viiper:              &s.Viiper,
			Window:              &s.Window,
			Steam:               &s.Steam,
		},
	}

	registerEventHandlers(eventRouter, cmdCtx, window, wv)

	server, apiAddr := s.runAPIServer(cmdCtx)
	if server == nil {
		return fmt.Errorf("cannot start local controller API")
	}
	defer server.Close()
	frontendAddr := s.FrontendAddress
	if frontendAddr == "" {
		frontendAddr = apiAddr
	}
	cmdCtx.APIAddr = &apiAddr

	wv.Navigate(frontendAddr)

	tray.Run(ctx, cmdCtx, trayNotifyCh)

	if s.UpdateNotify != "none" {
		go func() {
			ctx, cancel := context.WithTimeout(ctx, 10*time.Second)
			defer cancel()
			_, err := updateChecker.CheckForUpdate(ctx)
			if err != nil {
				slog.Error("Failed to check for updates", "error", err)
			}
		}()

	}
	if !s.Window.Show { // nolint
		go func() {
			winDispatcher.Schedule(func(w *sdl.Window, wv webview.WebView) any {
				if !s.Fullscreen {
					w.HideWindow()
				} else {
					if s.KeyboardMouseEmulation {
						err := extras.SetCursorHitTest(w, true)
						if err != nil {
							slog.Error("Failed setting window cursor hittest", "error", err)
						}
					} else {
						err := extras.SetCursorHitTest(w, false)
						if err != nil {
							slog.Error("Failed setting window cursor hittest", "error", err)
						}
					}
				}
				wv.SetVisible(false)
				return nil
			})
		}()
	}

	return s.run(ctx, cmdCtx, renderer, window, wv, eventRouter, winDispatcher)
}

// BaseContext lets an embedding host (SISR Studio) stop SISR without signals.
var BaseContext = context.Background()

func (s *SISR) run(
	ctx context.Context, session *cmd.SISRContext,
	renderer sdl.Renderer,
	window *sdl.Window,
	wv webview.WebView,
	router event.Router,
	dispatcher cmd.WindowDispatcher[any],
) error {
	var output outputSession
	defer output.close()
	defer studioState.Store(nil)
	for {
		// Don't schedule a replacement controller during session teardown.
		if ctx.Err() != nil {
			return nil
		}
		if session.SingleOutput {
			output.poll(ctx, session)
		}
		refreshStudioState(session, &output)
		select {
		case <-ctx.Done():
			return nil
		default:
		}
		ev, _ := sdl.WaitEventTimeout(s.targetFrameDuration)
		if ctx.Err() != nil {
			return nil
		}
		if ev != nil {
			router.RouteEvent(ctx, ev)
			drainEvents(ctx, router)
		}
		dispatcher.Dispatch(window, wv)
		if webview.HasUI && (time.Since(s.lastRenderTime) >= s.targetFrameDuration || ev == nil) {
			s.lastRenderTime = time.Now()
			wv.Tick()
			err := renderer.RenderClear()
			if err != nil {
				slog.Error("Failed to clear renderer", "error", err)
				return err
			}
			err = renderer.RenderPresent()
			if err != nil {
				slog.Error("Failed to present renderer", "error", err)
				return err
			}
		}

	}
}

func drainEvents(ctx context.Context, router event.Router) {
	// A continuously replenished SDL queue must not starve stop requests.
	for ctx.Err() == nil {
		ev, _ := sdl.PollEvent()
		if ev == nil {
			break
		}
		router.RouteEvent(ctx, ev)
	}
}

func (s *SISR) cleanup(c *config.Steam) {
	slog.Info("Shutting down")

	if s.NoSteam {
		return
	}

	slog.Info("Cleaning up CEF payloads...")
	err := cefpayloads.SISRCleanup(context.Background(), c)
	if err != nil {
		slog.Error("Failed to cleanup CEF payloads", "error", err)
	}
	err = helper.OpenURL("steam://forceinputappid/0")
	if err != nil {
		slog.Error("Failed to reset steam controller config", "error", err)
	}
}

func (s *SISR) checkInitialLaunch() {
	if s.InitialLaunch || s.NoSteam {
		// is ignored / irrelevant
		return
	}
	ownExecutable, err := helper.GetOwnExecutablePath()
	if err != nil {
		slog.Error("Failed to get own executable path", "error", err)
		return
	}
	markerPath := filepath.Join(filepath.Dir(ownExecutable), ".initial_setup_done")
	if _, err := os.Stat(markerPath); os.IsNotExist(err) {
		s.InitialLaunch = true
	}
}
