//go:build studio

package input

import (
	"context"
	"errors"
	"log/slog"

	"github.com/Alia5/SISR/config"
	"github.com/Alia5/VIIPER/embedded"
)

func (v *viiperBridge) connect(ctx context.Context, _ *config.Viiper) error {
	serverCtx, stop := context.WithCancel(ctx)
	client, done, err := embedded.Start(serverCtx, slog.Default())
	if err != nil {
		stop()
		return err
	}
	v.embeddedServer.Store(true)
	v.stopEmbedded = stop
	v.shutdown = serverCtx.Done()
	v.embeddedDone = done
	v.client = client
	if _, err = v.Ping(serverCtx); err != nil {
		// No bridge is returned to the caller on startup failure. This
		// path still owns a live endpoint until shutdown is acknowledged.
		return errors.Join(err, v.WaitForShutdown())
	}
	slog.Info("VIIPER in-process transport ready")
	return nil
}

// Only the standalone build may spawn an external service.
func (v *viiperBridge) trySpawnViiperServer() {}
