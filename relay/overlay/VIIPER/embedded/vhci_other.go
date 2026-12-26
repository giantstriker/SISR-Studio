//go:build !windows

package embedded

import "log/slog"

func releasePortsForService(_ uint16, _ *slog.Logger) {}
