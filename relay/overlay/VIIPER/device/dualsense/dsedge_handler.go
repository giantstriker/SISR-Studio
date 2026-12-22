package dualsense

import "github.com/Alia5/VIIPER/internal/server/api"

func init() {
	api.RegisterDevice("dualsenseedge", studioHandler{edge: true})
}
