//go:build studio && replay && windows

// This file is added to the embedded package only by the offline QA overlay.
// Auto-attach remains disabled. The one client is a USB/IP reader in the test.
package embedded

import (
	"context"

	"github.com/Alia5/VIIPER/viiperclient"
)

func StartOfflineReplay(ctx context.Context) (*viiperclient.Client, <-chan error, uint16, error) {
	ep, done, err := startEndpoint(ctx, nil, "127.0.0.1:0", false)
	if err != nil {
		return nil, nil, 0, err
	}
	return viiperclient.NewLocal(ep), done, ep.server.USB().GetListenPort(), nil
}
