//go:build windows

package embedded

import "github.com/Alia5/VIIPER/internal/server/api"

func defaultPlatformOpts() api.PlatformOpts {
	return api.PlatformOpts{AutoAttachWindowsNative: true}
}
