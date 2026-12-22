//go:build studio

package tray

import (
	"context"

	"github.com/Alia5/SISR/cmd"
)

// SteamInput Studio build: no separate tray icon, the Studio window controls the engine.
type TrayNotifyCh chan any

type UpdateAvailableNotification struct {
	Version string
}

func Run(ctx context.Context, _ *cmd.SISRContext, ch TrayNotifyCh) {
	go func() {
		for {
			select {
			case <-ctx.Done():
				return
			case <-ch:
			}
		}
	}()
}
