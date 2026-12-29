//! The way of each line of a picture: on a grid, with square corners, around every box.
//!
//! Lines that begin at the same part share their way until they part. Lines of different parts may
//! cross, but never lie on each other.

use super::place::{Boxes, GRID, Homes};
use super::{End, Place, Plan};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

/// What a step, a turn and a crossing cost, and to leave or reach a box at a side that is not the usual one
const STEP: u32 = 10;
const TURN: u32 = 80;
const CROSSING: u32 = 60;
const ODD_SIDE: u32 = 120;
const OFF_MIDDLE: u32 = 3;
/// To look at a cell takes about as long as to set up this many of them.
pub const LOOK: usize = 4;
/// What it costs that a part has a second place where lines leave it
const ANEW: u32 = 100;

const RIGHT: usize = 0;
const LEFT: usize = 1;
const DOWN: usize = 2;
const UP: usize = 3;
/// The other way is the number with its last bit turned.
const WAYS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// A cell of the grid, and the way that a line goes there
type Spot = (usize, usize);

/// The point where a line can meet a box: its cell, the way into the box, and what it costs
type Port = (usize, usize, u32);

pub struct Board<'a> {
    plan: &'a Plan,
    boxes: &'a Boxes,
    homes: &'a Homes,
    wide: i32,
    high: i32,
    wall: Vec<bool>,
    /// Which part has a line here, from left to right and from top to bottom. 0 is none.
    across: Vec<u32>,
    down: Vec<u32>,
    /// Where the lines of each part have been, and from where they came there
    trees: BTreeMap<End, BTreeMap<Spot, Option<Spot>>>,
    /// Where lines meet a box already
    met: BTreeMap<End, Vec<(usize, usize)>>,
    /// How many cells it may still look at. After that, no more lines are drawn.
    work: usize,
}

/// How wide and how high the grid for these boxes is
fn room(boxes: &Boxes, person: Place) -> (i32, i32) {
    let solid = || boxes.main.iter().chain(&boxes.groups).chain([&person]);
    (solid().map(|b| b.x + b.w).max().unwrap_or(0) / GRID + 10, solid().map(|b| b.y + b.h).max().unwrap_or(0) / GRID + 10)
}

/// How many cells the grid for these boxes has
pub fn cells(boxes: &Boxes) -> usize {
    let (wide, high) = room(boxes, Place { x: 0, y: 0, w: 0, h: 0 });
    usize::try_from(wide * high).unwrap_or(1).max(1)
}

impl<'a> Board<'a> {
    pub fn new(plan: &'a Plan, boxes: &'a Boxes, homes: &'a Homes, person: Place, work: usize) -> Self {
        let solid = || boxes.main.iter().chain(&boxes.groups).chain([&person]);
        let (wide, high) = room(boxes, person);
        let cells = usize::try_from(wide * high).unwrap_or(0);
        let mut board = Board {
            plan,
            boxes,
            homes,
            wide,
            high,
            wall: vec![false; cells],
            across: vec![0; cells],
            down: vec![0; cells],
            trees: BTreeMap::new(),
            met: BTreeMap::new(),
            work,
        };
        for b in solid() {
            for x in b.x / GRID - 1..=(b.x + b.w) / GRID + 1 {
                for y in b.y / GRID - 1..=(b.y + b.h) / GRID + 1 {
                    if let Some(cell) = board.cell(x, y) {
                        board.wall[cell] = true;
                    }
                }
            }
        }
        // The main path is a straight line.
        for (i, pair) in boxes.main.windows(2).enumerate() {
            let me = Self::number(End::Part(plan.main[i]));
            for x in (pair[0].x + pair[0].w) / GRID..=pair[1].x / GRID {
                if let Some(cell) = board.cell(x, boxes.middle / GRID) {
                    board.across[cell] = me;
                }
            }
        }
        board
    }

    /// A number for the part or the group that a line begins at
    fn number(end: End) -> u32 {
        match end {
            End::Part(p) => u32::try_from(p * 2 + 1).unwrap_or(u32::MAX),
            End::Group(g) => u32::try_from(g * 2 + 2).unwrap_or(u32::MAX),
        }
    }

    fn cell(&self, x: i32, y: i32) -> Option<usize> {
        ((0..self.wide).contains(&x) && (0..self.high).contains(&y)).then(|| usize::try_from(y * self.wide + x).unwrap_or(0))
    }

    fn at(&self, cell: usize) -> (i32, i32) {
        let cell = i32::try_from(cell).unwrap_or(0);
        (cell % self.wide, cell / self.wide)
    }

    fn next(&self, cell: usize, way: usize) -> Option<usize> {
        let (x, y) = self.at(cell);
        self.cell(x + WAYS[way].0, y + WAYS[way].1)
    }

    /// Where a line can meet a box. `usual` are the sides that cost nothing extra.
    fn ports(&self, end: End, usual: &[usize]) -> Vec<Port> {
        let mut ports = Vec::new();
        let mut add = |x: i32, y: i32, into: usize, off: i32| {
            let side = if usual.contains(&into) { 0 } else { ODD_SIDE };
            if let Some(cell) = self.cell(x, y) {
                ports.push((cell, into, side + off.unsigned_abs() * OFF_MIDDLE));
            }
        };
        let Some(place) = self.homes.place(self.boxes, end) else { return ports };
        // A line to a card in a group ends at the edge of the group, at the height of the card.
        if let End::Part(p) = end
            && let Some(frame) = self.homes.group(p).and_then(|g| self.boxes.groups.get(g))
        {
            let middle = (place.y + place.h / 2) / GRID;
            for off in [0, 1, -1] {
                add(frame.x / GRID - 2, middle + off, RIGHT, off * 4);
                add((frame.x + frame.w) / GRID + 2, middle + off, LEFT, off * 4);
            }
            return ports;
        }
        let (x, y, w, h) = (place.x / GRID, place.y / GRID, place.w / GRID, place.h / GRID);
        for row in 1..h {
            add(x - 2, y + row, RIGHT, 2 * row - h);
            add(x + w + 2, y + row, LEFT, 2 * row - h);
        }
        for column in 1..w {
            add(x + column, y - 2, DOWN, 2 * column - w);
            add(x + column, y + h + 2, UP, 2 * column - w);
        }
        ports
    }

    /// Finds the way of one line and draws it. None when there is no way.
    pub fn join(&mut self, line: usize) -> Option<Vec<(i32, i32)>> {
        let line = self.plan.lines[line];
        let on_main = |end: End| matches!(end, End::Part(p) if self.homes.group(p).is_none());
        // A port is named by the way into its box: a line that leaves to the right has a port that goes left.
        let first: &[usize] = if on_main(line.from) { &[LEFT, DOWN, UP] } else { &[LEFT, UP] };
        let last: &[usize] = if on_main(line.to) || matches!(line.to, End::Group(_)) { &[RIGHT, DOWN, UP] } else { &[RIGHT] };
        let (from, to) = (self.ports(line.from, first), self.ports(line.to, last));
        self.search(line.from, line.to, &from, &to)
    }

    fn search(&mut self, from: End, to: End, first: &[Port], last: &[Port]) -> Option<Vec<(i32, i32)>> {
        self.work = self.work.checked_sub(self.wall.len())?;
        let me = Self::number(from);
        // The side of a card is small, so there the ends of two lines may be closer.
        let apart = if matches!(to, End::Part(p) if self.homes.group(p).is_some()) { 1 } else { 2 };
        let near = |a: usize, b: usize| {
            let ((x, y), (u, v)) = (self.at(a), self.at(b));
            (x - u).abs() + (y - v).abs() < apart
        };
        let met = self.met.get(&to).map_or(&[][..], Vec::as_slice);
        let goals: Vec<Port> = last.iter().copied().filter(|(c, way, _)| !met.iter().any(|(m, w)| w == way && near(*c, *m))).collect();
        let mut goal: BTreeMap<usize, Vec<(usize, u32)>> = BTreeMap::new();
        for (cell, way, price) in &goals {
            goal.entry(*cell).or_default().push((*way, *price));
        }
        // The least that is left from a cell: the straight way to the nearest side of the goals
        let spots: Vec<(i32, i32)> = goals.iter().map(|(c, ..)| self.at(*c)).collect();
        let (west, east) = (spots.iter().map(|s| s.0).min()?, spots.iter().map(|s| s.0).max()?);
        let (north, south) = (spots.iter().map(|s| s.1).min()?, spots.iter().map(|s| s.1).max()?);
        let rest = |cell: usize| {
            let (x, y) = self.at(cell);
            ((west - x).max(x - east).max(0) + (north - y).max(y - south).max(0)).unsigned_abs() * STEP
        };

        const END: usize = 4;
        let cells = self.wall.len();
        let mut done: Vec<Option<Option<Spot>>> = vec![None; cells * 4];
        let mut heap = BinaryHeap::new();
        let mut turn = 0u32;
        // (what it costs with the least that is left, a number so that ties are always the same, what it costs, cell, way, from)
        let mut push = |heap: &mut BinaryHeap<_>, price: u32, left: u32, cell: usize, way: usize, by: Option<Spot>| {
            heap.push(Reverse((price + left, turn, price, cell, way, by)));
            turn += 1;
        };
        let tree = self.trees.get(&from);
        tree.into_iter().flat_map(BTreeMap::keys).for_each(|(cell, way)| push(&mut heap, 0, rest(*cell), *cell, *way, None));
        // A later line can also leave the box at a place of its own, when that is much shorter.
        let anew = if tree.is_some() { ANEW } else { 0 };
        first.iter().for_each(|(cell, into, price)| push(&mut heap, anew + price, rest(*cell), *cell, into ^ 1, None));
        let mut end = None;
        let mut looked = 0;
        while let Some(Reverse((_, _, price, cell, way, by))) = heap.pop() {
            if way >= END {
                end = by.map(|spot| (spot, way - END));
                break;
            }
            if self.wall[cell] || done[cell * 4 + way].is_some() {
                continue;
            }
            let other = |line: u32| line != 0 && line != me;
            let (across, down) = (other(self.across[cell]), other(self.down[cell]));
            if if way < DOWN { across } else { down } {
                continue;
            }
            done[cell * 4 + way] = Some(by);
            looked += 1;
            let crossed = across || down;
            if !crossed {
                for (into, more) in goal.get(&cell).into_iter().flatten() {
                    push(&mut heap, price + more + if *into == way { 0 } else { TURN }, 0, cell, END + into, Some((cell, way)));
                }
            }
            for turned in 0..4 {
                if turned == way ^ 1 || (turned != way && crossed) {
                    continue;
                }
                let Some(next) = self.next(cell, turned) else { continue };
                let crossing = other(self.across[next]) || other(self.down[next]);
                let more = STEP + if turned == way { 0 } else { TURN } + if crossing { CROSSING } else { 0 };
                push(&mut heap, price + more, rest(next), next, turned, Some((cell, way)));
            }
        }
        self.work = self.work.saturating_sub(looked * LOOK);
        let ((cell, way), into) = end?;

        // Back to where it began, and from there along the way of an earlier line
        let mut back = vec![(cell, way)];
        while let Some(Some(by)) = done[back[back.len() - 1].0 * 4 + back[back.len() - 1].1] {
            back.push(by);
        }
        let tree = self.trees.entry(from).or_default();
        while let Some(Some(by)) = tree.get(&back[back.len() - 1]).copied() {
            back.push(by);
        }
        back.reverse();
        for (i, spot) in back.iter().enumerate() {
            tree.entry(*spot).or_insert_with(|| i.checked_sub(1).map(|before| back[before]));
        }
        for (i, (cell, way)) in back.iter().enumerate() {
            let after = back.get(i + 1).map_or(into, |(_, way)| *way);
            for way in [*way, after] {
                if way < DOWN {
                    self.across[*cell] = me;
                } else {
                    self.down[*cell] = me;
                }
            }
        }
        self.met.entry(to).or_default().push((cell, into));

        // The two cells at each end are the wall around the box.
        let ((x, y), (u, v)) = (self.at(back[0].0), self.at(cell));
        let (out, into) = (WAYS[back[0].1], WAYS[into]);
        let mut all = vec![(x - 2 * out.0, y - 2 * out.1)];
        all.extend(back.iter().map(|(cell, _)| self.at(*cell)));
        all.push((u + 2 * into.0, v + 2 * into.1));
        Some(corners(&all).into_iter().map(|(x, y)| (x * GRID, y * GRID)).collect())
    }
}

/// Only the points where a line begins, turns and ends
fn corners(all: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::new();
    for point in all {
        if out.last() == Some(point) {
            continue;
        }
        if let [.., a, b] = out[..]
            && ((a.0 == b.0 && b.0 == point.0) || (a.1 == b.1 && b.1 == point.1))
        {
            out.pop();
        }
        out.push(*point);
    }
    out
}
