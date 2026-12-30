package harbor

import "fmt"

const Limit = 3

const (
	High Water = iota
	Low
)

var ErrGone, other = errors.New("gone"), 3

type Water int

type Tide struct {
	Height, Depth float64 `json:"height"`
	*Base
	at func(hour int) error
}

type Named interface {
	Name() string
	Show(w io.Writer, deep bool) (int, error)
}

func Find[T any](name string, days ...int) (own *Harbor, err error) {
	local := 3
	return nil, nil
}

func (h *Harbor[T]) Tides(days int) []Tide { return nil }
