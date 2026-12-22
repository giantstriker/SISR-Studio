//go:build studio

package webview

import "github.com/Alia5/SISR/sdl"

// HasUI is false: there is no SISR web UI to show, so UI toggles must not reveal the empty window.
const HasUI = false

// SteamInput Studio build: SISR's embedded web UI is replaced by the Studio front end.
// The SDL window stays (Steam overlay / input focus); this WebView does nothing.
type studioWebView struct{ visible bool }

func New(_ *sdl.Window, _, _ int, _ bool) (WebView, error) { return &studioWebView{}, nil }

func (w *studioWebView) Navigate(string)         {}
func (w *studioWebView) SetHTML(string)          {}
func (w *studioWebView) Eval(string)             {}
func (w *studioWebView) Bind(string, any) error  { return nil }
func (w *studioWebView) SetVisible(visible bool) { w.visible = visible }
func (w *studioWebView) Visible() bool           { return w.visible }
func (w *studioWebView) Resize(int, int)         {}
func (w *studioWebView) Tick()                   {}
func (w *studioWebView) Destroy()                {}
