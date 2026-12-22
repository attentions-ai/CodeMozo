use super::Knot;  // => import src/knot.rs::Knot

mod ropes;  // => import src/knot/tests/ropes.rs

#[test]
fn a_bow_is_tied() {
    let knot = "bow".tie();  // => call src/knot.rs::Knot.tie
    assert_eq!(knot, ropes::tied("bow"));  // => call src/knot/tests/ropes.rs::tied
}
