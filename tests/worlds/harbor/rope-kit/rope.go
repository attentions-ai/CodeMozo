// Package rope makes ropes and keeps them on spools.
package rope

import (
	"fmt"
	"io"

	"harbor.example/rope-kit/knot"
)

// Kind says what a rope is made of.
type Kind int

const (
	Hemp Kind = iota  // => ref ::Kind
	Nylon
	Wire
)

func (k Kind) Label() string {  // => ref ::Kind
	return fmt.Sprint(int(k))
}

// Spool holds rope until it is paid out.
type Spool struct {
	io.Writer
	length int
}

func (s *Spool) Pay(n int) int {  // => ref ::Spool
	s.length -= n  // => field ::Spool.length
	return s.length  // => field ::Spool.length
}

// Rope is a length of line with knots in it.
type Rope struct {
	*Spool  // => ref ::Spool; inherits ::Spool
	Kind  Kind  // => ref ::Kind
	Knots []knot.Knot  // => ref knot/knot.go::Knot
}

// Fastener is anything that holds a rope.
type Fastener interface {
	Hold(r *Rope) (bool, error)  // => ref ::Rope
}

func New(kind Kind, length int) (*Rope, error) {  // => ref ::Kind; ref ::Rope
	return &Rope{Spool: &Spool{length: length}, Kind: kind}, nil  // => call ::Spool; call ::Rope; field ::Rope.Spool; field ::Rope.Kind; field ::Spool.length
}
