//go:build !studio

package input

import (
	"context"
	"errors"
	"log/slog"
	"os"
	"os/exec"
	"path/filepath"
	"time"

	"github.com/Alia5/SISR/config"
	"github.com/Alia5/SISR/helper"
	"github.com/Alia5/VIIPER/viiperclient"
)

func (v *viiperBridge) trySpawnViiperServer() {
	slog.Debug("Attempting to spawn bundled VIIPER")
	ownExecutable, err := helper.GetOwnExecutablePath()
	if err != nil {
		slog.Error("viiper_spawn: couldn't detect own executable", "error", err)
	}
	viiperPath := filepath.Join(filepath.Dir(ownExecutable), "viiper.exe")
	if _, err := os.Stat(viiperPath); os.IsNotExist(err) {
		slog.Error("viiper_spawn: viiper.exe not found next to SISR executable", "path", viiperPath)
		return
	}

	cmd := exec.Command(viiperPath, "server", "--log.file=viiper.log", "--update-notify=none")
	err = cmd.Start()
	if err != nil {
		slog.Error("viiper_spawn: failed to start VIIPER server process", "error", err)
		return
	}
	go func() {
		_ = cmd.Wait()
	}()
	slog.Info("viiper_spawn: VIIPER server process started", "pid", cmd.Process.Pid)
	go func() {
		for range 10 {
			time.Sleep(1 * time.Second)
			ctx, cancel := context.WithTimeout(context.Background(), startupPingTimeout)
			r, err := v.Ping(ctx)
			if err == nil {
				slog.Info("viiper_spawn: successfully connected to VIIPER server", "version", r.Version)
				cancel()
				if v.shutdown != nil {
					<-v.shutdown
					err = cmd.Process.Kill()
					if err != nil && !errors.Is(err, os.ErrProcessDone) {
						slog.Error("viiper_spawn: failed to stop VIIPER server process", "pid", cmd.Process.Pid, "error", err)
						return
					}
					slog.Info("viiper_spawn: stopped VIIPER server process", "pid", cmd.Process.Pid)
				}

				return
			}
			cancel()
		}
	}()
}

func (v *viiperBridge) connect(ctx context.Context, cfg *config.Viiper) error {
	address := defaultAddress
	if cfg != nil && cfg.Address != "" {
		address = cfg.Address
	}
	var client *viiperclient.Client
	if cfg != nil && cfg.Password != "" {
		client = viiperclient.NewWithPassword(address, cfg.Password)
	} else {
		client = viiperclient.New(address)
	}

	v.client = client
	go func() {
		ctx, cancel := context.WithTimeout(ctx, startupPingTimeout)
		defer cancel()
		if _, err := v.Ping(ctx); err != nil {
			slog.Error("Initial VIIPER ping failed", "error", err)
		}
	}()
	return nil
}
