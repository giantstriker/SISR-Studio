//go:build studio

package input

import (
	"context"
	"log/slog"

	"github.com/Alia5/SISR/config"
	"github.com/Alia5/VIIPER/embedded"
)

func (v *viiperBridge) connect(ctx context.Context, _ *config.Viiper) error {
	client, done, err := embedded.Start(ctx, slog.Default())
	if err != nil {
		return err
	}
	v.embeddedServer.Store(true)
	v.client = client
	go func() {
		if err := <-done; err != nil {
			slog.Error("VIIPER stopped", "error", err)
		}
	}()
	_, err = v.Ping(ctx)
	if err == nil {
		slog.Info("VIIPER in-process transport ready")
	}
	return err
}

// Only the standalone build may spawn an external service.
func (v *viiperBridge) trySpawnViiperServer() {}
