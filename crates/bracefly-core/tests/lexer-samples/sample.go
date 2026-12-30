// Package shop is made up.
package shop

import (
	"context"
	log "log/slog"
)

const MaxSize = 1 << 10

type Item struct {
	Name  string `json:"name,omitempty"`
	Price float64
	next  *Item
}

type Store interface {
	Find(ctx context.Context, key string) (*Item, error)
}

type Handler func(w http.ResponseWriter, r *http.Request)

var items = map[string]Item{
	"a": {Name: "b", Price: 1.5e3},
}

func New(size int) *Shop {
	return &Shop{size: size, done: make(chan struct{})}
}

func (s *Shop) Run(ctx context.Context) error {
	defer s.mu.Unlock()
	go func() {
		s.done <- struct{}{}
	}()
	for i, item := range s.items {
		if item.next == nil && i > 0x1F {
			continue
		}
		log.Info("item\t%s\n", item.Name, 'x', '\'')
	}
	switch x := s.size; x {
	case 1, limit:
		fallthrough
	default:
		return errors.New(`raw \n
text`)
	}
	select {
	case <-ctx.Done():
		return ctx.Err()
	}
}

func Map[T, U any](list []T, f func(T) U) []U {
	/* A block
	   comment. */
	var result []U
	return append(result, f(list[0]))
}
