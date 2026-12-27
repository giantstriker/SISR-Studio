package usbip

import (
	"container/list"
	"context"
	"sync"
)

// InputOrder serializes reads of one input endpoint, including the final write.
// Reserve in the receive loop, never in the asynchronous transfer goroutine.
// Control, output and unlink operations remain free to run while input waits.
type InputOrder struct {
	mu       sync.Mutex
	requests list.List
}

// InputTurn is a pending host read. It holds no samples or report history.
type InputTurn struct {
	order *InputOrder
	node  *list.Element
	ready chan struct{}
}

func (q *InputOrder) Reserve() *InputTurn {
	q.mu.Lock()
	defer q.mu.Unlock()
	t := &InputTurn{order: q}
	// Common case: a single outstanding request needs no wakeup channel.
	if q.requests.Len() != 0 {
		t.ready = make(chan struct{})
	}
	t.node = q.requests.PushBack(t)
	return t
}

// Wait happens before the per-read idle timer starts. A canceled waiter can
// leave the middle of the queue immediately without overtaking its predecessor.
func (t *InputTurn) Wait(ctx context.Context) bool {
	if t.ready != nil {
		select {
		case <-ctx.Done():
			return false
		case <-t.ready:
		}
	}
	return ctx.Err() == nil
}

// Finish is required even when Wait is canceled. Only the first pending
// request may wake a successor, and only after its response has been written.
func (t *InputTurn) Finish() {
	q := t.order
	q.mu.Lock()
	defer q.mu.Unlock()
	if t.node == nil {
		return
	}
	front := q.requests.Front() == t.node
	q.requests.Remove(t.node)
	t.node = nil
	if front {
		if next := q.requests.Front(); next != nil {
			close(next.Value.(*InputTurn).ready)
		}
	}
}
