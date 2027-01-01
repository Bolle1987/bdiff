// Copyright (c) 2027 Bolle - https://github.com/Bolle1987

use std::borrow::Cow;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

use similar::DiffOp;

mod myers;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Options {
    pub ignore_case: bool,
    /// Any Unicode whitespace, not only blanks.
    pub ignore_all_blanks: bool,
    pub ignore_blank_amount: bool,
    pub ignore_leading_blanks: bool,
    pub ignore_trailing_blanks: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tag {
    Equal,
    /// One side may be empty when the blocks differ in length.
    Change,
    Left,
    Right,
}

/// 1-based line number and the original, unnormalised text.
pub type Cell = Option<(usize, String)>;

#[derive(Clone, Debug)]
pub struct Row {
    pub left: Cell,
    pub right: Cell,
    pub tag: Tag,
}

#[derive(Debug, Default)]
pub struct Comparison {
    pub rows: Vec<Row>,
    pub blocks: Vec<Range<usize>>,
}

impl Comparison {
    pub fn identical(&self) -> bool {
        self.blocks.is_empty()
    }
}

pub fn is_binary(bytes: &[u8]) -> bool {
    bytes.contains(&0)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Decoded<'a> {
    Text(Cow<'a, str>),
    Binary,
    Invalid,
}

pub fn decode_cancellable<'a>(bytes: &'a [u8], cancel: &AtomicBool) -> Option<Decoded<'a>> {
    if cancel.load(Ordering::Relaxed) { return None; }
    let utf16 = |rest: &[u8], be: bool| {
        if rest.len() % 2 != 0 {
            return Some(Decoded::Invalid);
        }
        let units = rest.chunks_exact(2).map(|p| if be { u16::from_be_bytes([p[0], p[1]]) } else { u16::from_le_bytes([p[0], p[1]]) });
        let mut text = String::new();
        let mut binary = false;
        for (index, character) in char::decode_utf16(units).enumerate() {
            if index % 16_384 == 0 && cancel.load(Ordering::Relaxed) { return None; }
            let Ok(character) = character else { return Some(Decoded::Invalid) };
            binary |= character == '\0';
            if !binary {
                text.try_reserve(character.len_utf8()).ok()?;
                text.push(character);
            }
        }
        Some(if binary { Decoded::Binary } else { Decoded::Text(Cow::Owned(text)) })
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => return utf16(rest, false),
        [0xFE, 0xFF, rest @ ..] => return utf16(rest, true),
        _ => {}
    }
    for chunk in bytes.chunks(64 * 1024) {
        if cancel.load(Ordering::Relaxed) { return None; }
        if is_binary(chunk) { return Some(Decoded::Binary); }
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => Some(Decoded::Text(Cow::Borrowed(s.strip_prefix('\u{FEFF}').unwrap_or(s)))),
        Err(_) if bytes.starts_with(b"\xEF\xBB\xBF") => Some(Decoded::Invalid),
        Err(_) => decode_windows_1252(bytes, cancel),
    }
}

fn decode_windows_1252<'a>(bytes: &'a [u8], cancel: &AtomicBool) -> Option<Decoded<'a>> {
    const SPECIAL: [char; 32] = [
        '€', '\0', '‚', 'ƒ', '„', '…', '†', '‡',
        'ˆ', '‰', 'Š', '‹', 'Œ', '\0', 'Ž', '\0',
        '\0', '‘', '’', '“', '”', '•', '–', '—',
        '˜', '™', 'š', '›', 'œ', '\0', 'ž', 'Ÿ',
    ];
    let mut text = String::new();
    for chunk in bytes.chunks(16 * 1024) {
        if cancel.load(Ordering::Relaxed) { return None; }
        for &byte in chunk {
            let character = match byte {
                0x80..=0x9F => SPECIAL[(byte - 0x80) as usize],
                _ => char::from(byte),
            };
            if character == '\0' { return Some(Decoded::Invalid); }
            text.try_reserve(character.len_utf8()).ok()?;
            text.push(character);
        }
    }
    Some(Decoded::Text(Cow::Owned(text)))
}

fn normalise(line: &str, o: Options) -> Option<Cow<'_, str>> {
    let mut s = Cow::Borrowed(line);
    if o.ignore_all_blanks {
        if line.contains(char::is_whitespace) {
            let mut text = String::new();
            text.try_reserve_exact(line.len()).ok()?;
            text.extend(line.chars().filter(|c| !c.is_whitespace()));
            s = Cow::Owned(text);
        }
    } else {
        let line = if o.ignore_leading_blanks { line.trim_start() } else { line };
        s = Cow::Borrowed(if o.ignore_trailing_blanks { line.trim_end() } else { line });
        if o.ignore_blank_amount {
            let body = s.trim();
            if !body.is_empty() {
                let mut normalized = String::new();
                normalized.try_reserve_exact(s.len()).ok()?;
                normalized.push_str(&s[..s.len() - s.trim_start().len()]);
                let mut words = body.split_whitespace();
                normalized.push_str(words.next().unwrap());
                for word in words {
                    normalized.push(' ');
                    normalized.push_str(word);
                }
                normalized.push_str(&s[s.trim_end().len()..]);
                s = Cow::Owned(normalized);
            }
        }
    }
    if o.ignore_case {
        use caseless::Caseless;
        let mut folded = String::new();
        for c in s.chars().default_case_fold() {
            folded.try_reserve(c.len_utf8()).ok()?;
            folded.push(c);
        }
        s = Cow::Owned(folded);
    }
    Some(s)
}

fn split_lines<'a>(text: &'a str, cancel: &AtomicBool) -> Option<Vec<&'a str>> {
    let mut v = Vec::new();
    let bytes = text.as_bytes();
    let (mut start, mut i) = (0, 0);
    let mut next_check = 0;
    while i < bytes.len() {
        if i >= next_check {
            if cancel.load(Ordering::Relaxed) { return None; }
            next_check = i + 16 * 1024;
        }
        match bytes[i] {
            b'\n' => {
                v.try_reserve(1).ok()?;
                v.push(&text[start..i]);
                i += 1;
                start = i;
            }
            b'\r' => {
                v.try_reserve(1).ok()?;
                v.push(&text[start..i]);
                i += if bytes.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < text.len() {
        v.try_reserve(1).ok()?;
        v.push(&text[start..]);
    }
    Some(v)
}

fn cell(line: &str, index: usize) -> Option<(usize, String)> {
    let mut text = String::new();
    text.try_reserve_exact(line.len()).ok()?;
    text.push_str(line);
    Some((index + 1, text))
}

pub fn compare_cancellable(left: &str, right: &str, opts: Options, cancel: &AtomicBool) -> Option<Comparison> {
    if cancel.load(Ordering::Relaxed) { return None; }
    if left.len() == right.len() {
        let chunks = left.as_bytes().chunks(64 * 1024).zip(right.as_bytes().chunks(64 * 1024));
        let mut identical = true;
        for (a, b) in chunks {
            if cancel.load(Ordering::Relaxed) { return None; }
            if a != b {
                identical = false;
                break;
            }
        }
        if identical {
            let lines = split_lines(left, cancel)?;
            let mut rows = Vec::new();
            rows.try_reserve_exact(lines.len()).ok()?;
            for (index, line) in lines.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) { return None; }
                rows.push(Row { left: Some(cell(line, index)?), right: Some(cell(line, index)?), tag: Tag::Equal });
            }
            return Some(Comparison { rows, ..Comparison::default() });
        }
    }
    let l = split_lines(left, cancel)?;
    let r = split_lines(right, cancel)?;
    fn normalised<'a>(lines: &[&'a str], opts: Options, cancel: &AtomicBool) -> Option<Vec<Cow<'a, str>>> {
        let mut result = Vec::new();
        result.try_reserve_exact(lines.len()).ok()?;
        for line in lines {
            if cancel.load(Ordering::Relaxed) { return None; }
            result.push(normalise(line, opts)?);
        }
        Some(result)
    }
    let ln = normalised(&l, opts, cancel)?;
    let rn = normalised(&r, opts, cancel)?;

    let ops = myers::operations(&ln, &rn, cancel)?;
    drop((ln, rn));
    let mut rows = Vec::new();
    rows.try_reserve_exact(l.len().max(r.len())).ok()?;
    let mut blocks = Vec::new();

    for op in &ops {
        if cancel.load(Ordering::Relaxed) { return None; }
        let start = rows.len();
        match *op {
            DiffOp::Equal { old_index, new_index, len } => {
                for k in 0..len {
                    if k % 1024 == 0 && cancel.load(Ordering::Relaxed) { return None; }
                    rows.try_reserve(1).ok()?;
                    rows.push(Row { left: Some(cell(l[old_index + k], old_index + k)?), right: Some(cell(r[new_index + k], new_index + k)?), tag: Tag::Equal });
                }
                continue;
            }
            DiffOp::Delete { old_index, old_len, .. } => {
                for k in 0..old_len {
                    if k % 1024 == 0 && cancel.load(Ordering::Relaxed) { return None; }
                    rows.try_reserve(1).ok()?;
                    rows.push(Row { left: Some(cell(l[old_index + k], old_index + k)?), right: None, tag: Tag::Left });
                }
            }
            DiffOp::Insert { new_index, new_len, .. } => {
                for k in 0..new_len {
                    if k % 1024 == 0 && cancel.load(Ordering::Relaxed) { return None; }
                    rows.try_reserve(1).ok()?;
                    rows.push(Row { left: None, right: Some(cell(r[new_index + k], new_index + k)?), tag: Tag::Right });
                }
            }
            DiffOp::Replace { old_index, old_len, new_index, new_len } => {
                let n = old_len.max(new_len);
                for k in 0..n {
                    if k % 1024 == 0 && cancel.load(Ordering::Relaxed) { return None; }
                    let left = if k < old_len { Some(cell(l[old_index + k], old_index + k)?) } else { None };
                    let right = if k < new_len { Some(cell(r[new_index + k], new_index + k)?) } else { None };
                    rows.try_reserve(1).ok()?;
                    rows.push(Row { left, right, tag: Tag::Change });
                }
            }
        }
        blocks.try_reserve(1).ok()?;
        blocks.push(start..rows.len());
    }

    Some(Comparison { rows, blocks })
}
