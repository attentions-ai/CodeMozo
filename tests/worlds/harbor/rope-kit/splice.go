package rope

import "harbor.example/rope-kit/knot"

func (r *Rope) Splice(other *Rope) *Rope {  // => ref rope.go::Rope
	r.Pay(other.length)  // => call rope.go::Spool.Pay
	return r
}

func (r *Rope) Tie(k knot.Knot) error {  // => ref knot/knot.go::Knot; ref rope.go::Rope
	r.Knots = append(r.Knots, k)
	return k.Check()  // => call knot/knot.go::Knot.Check
}
