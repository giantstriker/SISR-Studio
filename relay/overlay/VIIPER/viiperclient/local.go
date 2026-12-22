package viiperclient

import (
	"context"
	"net"
)

// LocalEndpoint is bound to one embedded server lifetime, with no network fallback.
type LocalEndpoint interface {
	Call(context.Context, string, string) (string, error)
	Open(context.Context, uint32, string) (net.Conn, error)
}

func NewLocal(endpoint LocalEndpoint) *Client {
	if endpoint == nil {
		panic("nil VIIPER endpoint")
	}
	return WithTransport(&Transport{local: endpoint})
}
