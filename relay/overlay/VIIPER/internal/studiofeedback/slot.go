// Package studiofeedback bridges the interval between USB attachment and the
// first stream registration. It never sends device output to another session.
package studiofeedback

import (
	"sync"
	"time"
)

// Slot belongs to one device. An early USB report can precede registration.
// Until the first callback, only the most recent motor state is useful.
// Once running, deliver synchronously as before and never under a device lock.
type Slot[T any] struct {
	mu         sync.Mutex
	generation uint64
	send       func(T)
	pending    T
	at         time.Time
	flushing   bool
}

const maxAge = 300 * time.Millisecond

func (s *Slot[T]) Bind(f func(T)) func() {
	s.mu.Lock()
	s.generation++
	version := s.generation
	s.send = f
	flush := version == 1 && f != nil && !s.at.IsZero()
	s.flushing = flush
	if !flush {
		s.at = time.Time{}
	}
	s.mu.Unlock()
	// A net.Pipe has no write buffer. The peer may send its initial input
	// before reading feedback, so this cannot block the stream reader.
	if flush {
		go s.flush(version)
	}
	return func() {
		s.mu.Lock()
		if s.generation == version {
			s.send = nil
			s.flushing = false
			s.at = time.Time{}
		}
		s.mu.Unlock()
	}
}

func (s *Slot[T]) Emit(value T) {
	s.mu.Lock()
	if s.generation == 0 || s.flushing {
		s.pending = value
		s.at = time.Now()
		s.mu.Unlock()
		return
	}
	f := s.send
	s.mu.Unlock()
	if f != nil {
		f(value)
	}
}

func (s *Slot[T]) flush(version uint64) {
	for {
		s.mu.Lock()
		if s.generation != version || !s.flushing {
			s.mu.Unlock()
			return
		}
		if s.at.IsZero() || time.Since(s.at) > maxAge {
			s.at = time.Time{}
			s.flushing = false
			s.mu.Unlock()
			return
		}
		f, value := s.send, s.pending
		s.at = time.Time{}
		s.mu.Unlock()
		f(value)
	}
}
