//go:build studio

package ui

import "net/http"

// SteamInput Studio build: the SISR web front end is not embedded; only the REST API is served.
func Middleware(_ bool, _ bool) func(next http.Handler) http.Handler {
	return func(next http.Handler) http.Handler { return next }
}
