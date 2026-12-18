package main

import (
	"errors"
	"fmt"

	rope "harbor.example/rope-kit"
	"harbor.example/rope-kit/knot"
)

type Cleat struct {
	name string
}

func (c *Cleat) Hold(r *rope.Rope) (bool, error) {  // => ref ::Cleat; ref rope-kit:rope.go::Rope
	return r.Kind == rope.Wire, nil  // => ref rope-kit:rope.go::Wire; field rope-kit:rope.go::Rope.Kind
}

type Bollard = Cleat  // => ref ::Cleat

func fasten(f rope.Fastener, r *rope.Rope) {  // => ref rope-kit:rope.go::Fastener; ref rope-kit:rope.go::Rope
	switch v := f.(type) {
	case *Cleat:  // => ref ::Cleat
		v.Hold(r)  // => call ::Cleat.Hold
	default:
		v.Hold(r)  // => call rope-kit:rope.go::Fastener.Hold
	}
}

func main() {
	r, err := rope.New(rope.Hemp, 40)  // => call rope-kit:rope.go::New; ref rope-kit:rope.go::Hemp
	if err != nil {
		panic(err)
	}
	r.Tie(knot.Bowline())  // => call rope-kit:knot/knot.go::Bowline; call rope-kit:splice.go::Rope.Tie
	r.Pay(3)  // => call rope-kit:rope.go::Spool.Pay
	fmt.Println(r.Kind.Label())  // => call rope-kit:rope.go::Kind.Label; field rope-kit:rope.go::Rope.Kind
	for _, k := range r.Knots {  // => field rope-kit:rope.go::Rope.Knots
		k.Check()  // => call rope-kit:knot/knot.go::Knot.Check
	}
	c := new(Cleat)  // => ref ::Cleat
	fasten(c, r)  // => call ::fasten
	b := Bollard{name: "stern"}  // => call ::Cleat; ref ::Bollard; field ::Cleat.name
	b.Hold(r.Splice(r))  // => call ::Cleat.Hold; call rope-kit:splice.go::Rope.Splice
	if done, err := c.Hold(r); done {  // => call ::Cleat.Hold
		fmt.Println(errors.Join(err))
	}
	r.Write([]byte("x"))
}
