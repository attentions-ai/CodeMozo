//! Where the boxes of a picture go. The main path is a straight row, and each group goes above it,
//! below it, or to its right, where the lines are short and few.
//!
//! There are far too many ways to try them all, so this tries many small changes and keeps what
//! gets better. The changes come from a generator with a fixed start, and all sums are whole
//! numbers, so the same plan gives the same picture on every computer.

use super::{End, Group, Line, Place, Plan};
use std::collections::BTreeMap;

/// All places are on a grid of this size.
pub const GRID: i32 = 10;

/// A card, a card of the main path, the edge of a group, and the title in it
const CARD: (i32, i32) = (190, 40);
const STEP: (i32, i32) = (190, 80);
const EDGE: i32 = 10;
const TITLE: i32 = 30;

/// Where the first card of the main path begins, and how far apart the columns are
const FIRST: i32 = 120;
const COLUMN: i32 = 290;

/// The space between two groups, and between the main path and a group
const GAP: i32 = 40;

const STARTS: u64 = 8;
const CHANGES: usize = 2500;
/// A plan with more lines and groups than this gets fewer changes, because each one takes longer.
const ORDINARY: usize = 200;
const BEST: usize = 48;

/// Where a group goes: its column, its side of the main path, and its turn there
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seat {
    column: usize,
    side: Side,
    turn: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    Above,
    Below,
    /// In a column to the right of the main path, around its middle
    Beside,
}

/// The boxes of the main path, of the groups, and of the cards in them
pub struct Boxes {
    pub main: Vec<Place>,
    pub groups: Vec<Place>,
    pub cards: Vec<Vec<Place>>,
    /// The height of the main path
    pub middle: i32,
    /// The lowest edge
    pub bottom: i32,
}

/// A small generator of numbers (splitmix64)
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, end: usize) -> usize {
        usize::try_from(self.next() % end as u64).unwrap_or_default()
    }
}

fn size(group: &Group) -> (i32, i32) {
    if !group.framed() {
        return (CARD.0 + 2 * EDGE, CARD.1);
    }
    let rows = i32::try_from(group.parts.len()).unwrap_or(0) + i32::from(!group.more.is_empty());
    (CARD.0 + 2 * EDGE, TITLE + rows * (CARD.1 + EDGE))
}

/// The boxes when each group has the seat with its number
pub fn boxes(plan: &Plan, seats: &[Seat]) -> Boxes {
    let steps = i32::try_from(plan.main.len()).unwrap_or(0);
    let mut columns: BTreeMap<(usize, Side), Vec<(u32, usize)>> = BTreeMap::new();
    for (g, seat) in seats.iter().enumerate() {
        columns.entry((seat.column, seat.side)).or_default().push((seat.turn, g));
    }
    // First with the main path at height 0
    let (mut top, mut bottom) = (STEP.1 / 2, STEP.1 / 2);
    let mut groups = vec![Place { x: 0, y: 0, w: 0, h: 0 }; seats.len()];
    for ((column, side), mut here) in columns {
        here.sort_unstable();
        let x = FIRST + i32::try_from(column).unwrap_or(0) * COLUMN - EDGE;
        let tall: i32 = here.iter().map(|(_, g)| size(&plan.groups[*g]).1 + GAP).sum::<i32>() - GAP;
        let mut y = match side {
            Side::Beside => -(tall / 2) / GRID * GRID,
            Side::Above | Side::Below => STEP.1 / 2 + GAP + GRID,
        };
        for (_, g) in here {
            let (w, h) = size(&plan.groups[g]);
            groups[g] = Place { x, y: if side == Side::Above { -y - h } else { y }, w, h };
            top = top.max(-groups[g].y);
            bottom = bottom.max(groups[g].y + h);
            y += h + GAP;
        }
    }
    let middle = (top + 3 * GRID).div_euclid(GRID) * GRID;
    groups.iter_mut().for_each(|g| g.y += middle);
    let main = (0..steps).map(|i| Place { x: FIRST + i * COLUMN, y: middle - STEP.1 / 2, w: STEP.0, h: STEP.1 }).collect();
    let cards = plan.groups.iter().zip(&groups).map(|(group, at)| {
        let first = if group.framed() { TITLE } else { 0 };
        let card = |row: i32| Place { x: at.x + EDGE, y: at.y + first + row * (CARD.1 + EDGE), w: CARD.0, h: CARD.1 };
        (0..i32::try_from(group.parts.len()).unwrap_or(0)).map(card).collect()
    });
    let cards = cards.collect();
    Boxes { main, groups, cards, middle, bottom: middle + bottom }
}

/// Where each part of a plan is: on the main path, or in a group and there in which row
pub struct Homes(BTreeMap<usize, (Option<usize>, usize)>);

impl Homes {
    pub fn of(plan: &Plan) -> Self {
        let main = plan.main.iter().enumerate().map(|(i, p)| (*p, (None, i)));
        let cards = plan.groups.iter().enumerate().flat_map(|(g, group)| group.parts.iter().enumerate().map(move |(i, p)| (*p, (Some(g), i))));
        Homes(main.chain(cards).collect())
    }

    /// The group that a part is in, and None for a part of the main path
    pub fn group(&self, part: usize) -> Option<usize> {
        self.0.get(&part).and_then(|(g, _)| *g)
    }

    pub fn place(&self, boxes: &Boxes, end: End) -> Option<Place> {
        match end {
            End::Group(g) => boxes.groups.get(g).copied(),
            End::Part(p) => match self.0.get(&p)? {
                (None, i) => boxes.main.get(*i).copied(),
                (Some(g), i) => boxes.cards.get(*g)?.get(*i).copied(),
            },
        }
    }
}

/// How bad these places are: long lines, lines to the left, and a picture of an odd shape
fn cost(plan: &Plan, homes: &Homes, seats: &[Seat]) -> i64 {
    let boxes = boxes(plan, seats);
    let long = |line: &Line| {
        let (Some(a), Some(b)) = (homes.place(&boxes, line.from), homes.place(&boxes, line.to)) else { return 0 };
        let apart = (a.y + a.h / 2 - b.y - b.h / 2).abs();
        let way = if b.x >= a.x + a.w {
            b.x - a.x - a.w + apart
        } else if b.x + b.w <= a.x {
            a.x - b.x - b.w + apart + 260
        } else {
            let from_main = matches!(line.from, End::Part(p) if homes.group(p).is_none());
            (b.y - a.y - a.h).abs().min((a.y - b.y - b.h).abs()) + (a.x - b.x).abs() / 2 + if line.whole || from_main { 0 } else { 60 }
        };
        i64::from(way) * if line.whole { 16 } else { 10 }
    };
    let columns = seats.iter().map(|s| s.column + 1).max().unwrap_or(0).max(plan.main.len());
    let (w, h) = (i64::from(FIRST) + i64::try_from(columns).unwrap_or(0) * i64::from(COLUMN), i64::from(boxes.bottom.max(300)));
    let shape = (w * 15_000 / h - 30_000).max(0) + (19_500 - w * 15_000 / h).max(0) + w * h / 300;
    plan.lines.iter().map(long).sum::<i64>() + shape
}

/// The same places with the turns 0, 1, 2 …, so that two ways to say one thing are equal
fn in_turn(seats: &[Seat]) -> Vec<Seat> {
    let mut order: Vec<usize> = (0..seats.len()).collect();
    order.sort_by_key(|i| (seats[*i].column, seats[*i].side, seats[*i].turn, *i));
    let mut out = seats.to_vec();
    let mut turn = 0;
    for (at, i) in order.iter().enumerate() {
        let same = at > 0 && (seats[order[at - 1]].column, seats[order[at - 1]].side) == (seats[*i].column, seats[*i].side);
        turn = if same { turn + 1 } else { 0 };
        out[*i].turn = turn;
    }
    out
}

/// The best seats that were found, the best first
pub fn seats(plan: &Plan) -> Vec<Vec<Seat>> {
    let (steps, count) = (plan.main.len(), plan.groups.len());
    if count == 0 {
        return vec![Vec::new()];
    }
    let homes = Homes::of(plan);
    let any = |dice: &mut Dice| {
        let column = dice.below(steps + 2);
        let side = if column >= steps {
            Side::Beside
        } else if dice.below(2) == 0 {
            Side::Above
        } else {
            Side::Below
        };
        Seat { column, side, turn: u32::try_from(dice.next() >> 32).unwrap_or(0) }
    };
    let changes = (CHANGES * ORDINARY / (plan.lines.len() + count).max(ORDINARY)).max(CHANGES / 10);
    let changes = i64::try_from(changes).unwrap_or(1);
    let mut found: BTreeMap<(i64, Vec<Seat>), ()> = BTreeMap::new();
    for start in 0..STARTS {
        let mut dice = Dice(start + 1);
        let mut now: Vec<Seat> = (0..count).map(|_| any(&mut dice)).collect();
        let mut value = cost(plan, &homes, &now);
        for change in 0..changes {
            let mut next = now.clone();
            let one = dice.below(count);
            next[one] = any(&mut dice);
            if count > 1 && dice.below(10) < 3 {
                let (a, b) = (dice.below(count), dice.below(count));
                next.swap(a, b);
            }
            let worth = cost(plan, &homes, &next);
            // At first a change may also make it worse, so that the search does not stop at the first good place.
            let left = changes - change;
            let room = 6000 * left * left / (changes * changes);
            let luck = i64::try_from(dice.next() % 1000).unwrap_or(0);
            if worth < value || worth - value < room * luck / 1000 {
                (now, value) = (next, worth);
                if found.len() < BEST || found.last_key_value().is_some_and(|((worst, _), ())| value < *worst) {
                    found.insert((value, in_turn(&now)), ());
                    if found.len() > BEST {
                        found.pop_last();
                    }
                }
            }
        }
    }
    found.into_keys().map(|(_, seats)| seats).collect()
}
