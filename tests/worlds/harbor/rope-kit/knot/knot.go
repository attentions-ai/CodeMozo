package knot

type Knot struct {
	Name string
}

func (k Knot) Check() error {  // => ref ::Knot
	return nil
}

func Bowline() Knot {  // => ref ::Knot
	return Knot{Name: "bowline"}  // => call ::Knot; field ::Knot.Name
}
