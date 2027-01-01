// Copyright (c) 2027 Bolle - https://github.com/Bolle1987
// Adapted from similar 2.7.0 (Apache-2.0), based on the Myers implementation by Brandon Williams.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

use similar::algorithms::{Capture, Compact, DiffHook, Replace};
use similar::DiffOp;

struct Frontier {
    positions: Vec<usize>,
    origin: isize,
}

impl Frontier {
    fn new(radius: usize) -> Option<Self> {
        let n = radius.checked_mul(2)?.checked_add(3)?;
        let mut positions = Vec::new();
        positions.try_reserve_exact(n).ok()?;
        positions.resize(n, 0);
        Some(Self { positions, origin: radius as isize + 1 })
    }

    fn position(&self, diagonal: isize) -> usize {
        self.positions[(self.origin + diagonal) as usize]
    }

    fn advance(&self, diagonal: isize, distance: isize) -> usize {
        if diagonal == -distance || (diagonal != distance && self.position(diagonal - 1) < self.position(diagonal + 1)) {
            self.position(diagonal + 1)
        } else {
            self.position(diagonal - 1) + 1
        }
    }

    fn set(&mut self, diagonal: isize, x: usize) {
        self.positions[(self.origin + diagonal) as usize] = x;
    }
}

fn midpoint(old: &[Cow<'_, str>], new: &[Cow<'_, str>], cancel: &AtomicBool) -> Option<(usize, usize)> {
    let radius = (old.len() + new.len()).div_ceil(2);
    let delta = old.len() as isize - new.len() as isize;
    let odd = delta % 2 != 0;
    let mut forward = Frontier::new(radius)?;
    let mut reverse = Frontier::new(radius)?;
    for distance in 0..=radius as isize {
        for backward in [false, true] {
            let (active, other) = if backward { (&mut reverse, &forward) } else { (&mut forward, &reverse) };
            for diagonal in (-distance..=distance).rev().step_by(2) {
                if cancel.load(Ordering::Relaxed) { return None; }
                let start_x = active.advance(diagonal, distance);
                let start_y = (start_x as isize - diagonal) as usize;
                let (mut x, mut y) = (start_x, start_y);
                while x < old.len() && y < new.len() {
                    let equal = if backward { old[old.len() - 1 - x] == new[new.len() - 1 - y] } else { old[x] == new[y] };
                    if !equal { break; }
                    if cancel.load(Ordering::Relaxed) { return None; }
                    x += 1;
                    y += 1;
                }
                active.set(diagonal, x);
                let opposite = delta - diagonal;
                let reach = if backward { distance } else { distance - 1 };
                if backward != odd && opposite.abs() <= reach && x + other.position(opposite) >= old.len() {
                    return Some(if backward { (old.len() - x, new.len() - y) } else { (start_x, start_y) });
                }
            }
        }
    }
    unreachable!()
}

enum Task {
    Compare(Range<usize>, Range<usize>),
    Unmatched(Range<usize>, Range<usize>),
    Equal(usize, usize, usize),
}

#[derive(Debug, PartialEq, Eq)]
enum Matches {
    None,
    One(usize, usize),
    Multiple,
}

fn shared_lines(a: &[Cow<'_, str>], b: &[Cow<'_, str>], cancel: &AtomicBool) -> Option<Matches> {
    let swapped = a.len() > b.len();
    let (short, long) = if swapped { (b, a) } else { (a, b) };
    let mut positions = HashMap::new();
    for (index, line) in short.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) { return None; }
        positions.try_reserve(1).ok()?;
        positions.entry(line.as_ref()).and_modify(|position| *position = None).or_insert(Some(index));
    }
    let mut result = Matches::None;
    for (index, line) in long.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) { return None; }
        if let Some(position) = positions.get(line.as_ref()) {
            match (position, &result) {
                (Some(other), Matches::None) => {
                    result = if swapped { Matches::One(index, *other) } else { Matches::One(*other, index) };
                }
                _ => return Some(Matches::Multiple),
            }
        }
    }
    Some(result)
}

pub(super) fn operations(old: &[Cow<'_, str>], new: &[Cow<'_, str>], cancel: &AtomicBool) -> Option<Vec<DiffOp>> {
    let mut output = Compact::new(Replace::new(Capture::new()), old, new);
    let mut tasks = Vec::new();
    tasks.try_reserve(1).ok()?;
    tasks.push(Task::Compare(0..old.len(), 0..new.len()));
    while let Some(task) = tasks.pop() {
        tasks.try_reserve(4).ok()?;
        if cancel.load(Ordering::Relaxed) { return None; }
        let (mut a, mut b) = match task {
            Task::Equal(x, y, n) => { output.equal(x, y, n).unwrap(); continue; }
            Task::Unmatched(a, b) => {
                if !a.is_empty() { output.delete(a.start, a.len(), b.start).unwrap(); }
                if !b.is_empty() { output.insert(a.end, b.start, b.len()).unwrap(); }
                continue;
            }
            Task::Compare(a, b) => (a, b),
        };
        let (start_a, start_b) = (a.start, b.start);
        while !a.is_empty() && !b.is_empty() && old[a.start] == new[b.start] {
            if cancel.load(Ordering::Relaxed) { return None; }
            a.start += 1;
            b.start += 1;
        }
        if a.start > start_a { output.equal(start_a, start_b, a.start - start_a).unwrap(); }
        let end_a = a.end;
        while !a.is_empty() && !b.is_empty() && old[a.end - 1] == new[b.end - 1] {
            if cancel.load(Ordering::Relaxed) { return None; }
            a.end -= 1;
            b.end -= 1;
        }
        if a.end < end_a { tasks.push(Task::Equal(a.end, b.end, end_a - a.end)); }
        if a.is_empty() {
            if !b.is_empty() { output.insert(a.start, b.start, b.len()).unwrap(); }
        } else if b.is_empty() {
            output.delete(a.start, a.len(), b.start).unwrap();
        } else {
            if start_a == 0 && start_b == 0 && end_a == old.len() && a.len() + b.len() >= 4096 {
                match shared_lines(&old[a.clone()], &new[b.clone()], cancel)? {
                    Matches::None => {
                        tasks.push(Task::Unmatched(a, b));
                        continue;
                    }
                    Matches::One(x, y) => {
                        let (x, y) = (a.start + x, b.start + y);
                        tasks.push(Task::Unmatched(x + 1..a.end, y + 1..b.end));
                        tasks.push(Task::Equal(x, y, 1));
                        tasks.push(Task::Unmatched(a.start..x, b.start..y));
                        continue;
                    }
                    Matches::Multiple => {}
                }
            }
            let (x, y) = midpoint(&old[a.clone()], &new[b.clone()], cancel)?;
            let (x, y) = (a.start + x, b.start + y);
            tasks.push(Task::Compare(x..a.end, y..b.end));
            tasks.push(Task::Compare(a.start..x, b.start..y));
        }
    }
    output.finish().unwrap();
    Some(output.into_inner().into_inner().into_ops())
}
