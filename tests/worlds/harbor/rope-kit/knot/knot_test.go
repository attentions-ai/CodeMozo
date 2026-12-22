package knot

import "testing"

// A test beside the code it tests, as Go keeps them.
func TestBowline(t *testing.T) {
	k := Bowline()  // => call knot/knot.go::Bowline
	if err := k.Check(); err != nil {  // => call knot/knot.go::Knot.Check
		t.Fatal(err)
	}
}
