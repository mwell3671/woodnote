use crate::pinyin_syllables::PINYIN_SYLLABLES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PinyinQuality {
    Exact,
    Prefix,
    Substring,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PinyinSpan {
    pub quality: PinyinQuality,
    pub start: usize,
    pub end: usize,
}

enum Reading {
    Ascii(char),
    Han(&'static [&'static str]),
}

struct Unit {
    byte_start: usize,
    byte_end: usize,
    reading: Reading,
}

impl Unit {
    fn consumed_lengths(&self, rest: &str) -> Vec<usize> {
        match self.reading {
            Reading::Ascii(ch) => {
                if rest.starts_with(ch) {
                    vec![ch.len_utf8()]
                } else {
                    Vec::new()
                }
            }
            Reading::Han(syllables) => syllables
                .iter()
                .filter(|syllable| rest.starts_with(**syllable))
                .map(|syllable| syllable.len())
                .collect(),
        }
    }

    fn has_initial(&self, letter: char) -> bool {
        match self.reading {
            Reading::Ascii(ch) => ch.is_ascii_alphabetic() && ch == letter,
            Reading::Han(syllables) => syllables
                .iter()
                .any(|syllable| syllable.as_bytes().first() == Some(&(letter as u8))),
        }
    }
}

fn syllables_for(ch: char) -> Option<&'static [&'static str]> {
    PINYIN_SYLLABLES
        .binary_search_by_key(&ch, |&(c, _)| c)
        .ok()
        .map(|index| PINYIN_SYLLABLES[index].1)
}

fn segments(name: &str) -> Vec<Vec<Unit>> {
    let mut out: Vec<Vec<Unit>> = Vec::new();
    let mut current: Vec<Unit> = Vec::new();
    for (byte_start, ch) in name.char_indices() {
        let reading = if ch.is_ascii_alphanumeric() {
            Some(Reading::Ascii(ch.to_ascii_lowercase()))
        } else {
            syllables_for(ch).map(Reading::Han)
        };
        match reading {
            Some(reading) => current.push(Unit {
                byte_start,
                byte_end: byte_start + ch.len_utf8(),
                reading,
            }),
            None if ch.is_ascii() && !ch.is_ascii_alphanumeric() => {}
            None => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn better(current: Option<PinyinSpan>, candidate: PinyinSpan) -> Option<PinyinSpan> {
    let rank = |quality| match quality {
        PinyinQuality::Exact => 0,
        PinyinQuality::Prefix => 1,
        PinyinQuality::Substring => 2,
    };
    match current {
        Some(existing) if rank(existing.quality) <= rank(candidate.quality) => Some(existing),
        _ => Some(candidate),
    }
}

pub(crate) fn full_pinyin_match(name: &str, token: &str) -> Option<PinyinSpan> {
    if token.len() < 2 || !token.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        return None;
    }
    let byte_len = token.len();
    let mut best: Option<PinyinSpan> = None;
    for segment in segments(name) {
        for start in 0..segment.len() {
            let mut positions = vec![false; byte_len + 1];
            positions[0] = true;
            for (offset, unit) in segment.iter().enumerate().skip(start) {
                let mut next = vec![false; byte_len + 1];
                let mut any = false;
                for (matched, reachable) in positions.iter().copied().enumerate() {
                    if !reachable {
                        continue;
                    }
                    if matched == byte_len {
                        next[matched] = true;
                        any = true;
                        continue;
                    }
                    for consumed in unit.consumed_lengths(&token[matched..]) {
                        next[matched + consumed] = true;
                        any = true;
                    }
                }
                if next[byte_len] {
                    let quality = if start == 0 && offset + 1 == segment.len() {
                        PinyinQuality::Exact
                    } else if start == 0 {
                        PinyinQuality::Prefix
                    } else {
                        PinyinQuality::Substring
                    };
                    best = better(
                        best,
                        PinyinSpan {
                            quality,
                            start: segment[start].byte_start,
                            end: unit.byte_end,
                        },
                    );
                    break;
                }
                if !any {
                    break;
                }
                positions = next;
            }
        }
    }
    best
}

pub(crate) fn initials_match(name: &str, token: &str) -> Option<PinyinSpan> {
    if token.len() < 2 || !token.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return None;
    }
    let letters: Vec<char> = token.chars().collect();
    let mut best: Option<PinyinSpan> = None;
    for segment in segments(name) {
        if letters.len() > segment.len() {
            continue;
        }
        for start in 0..=segment.len() - letters.len() {
            let matched = letters
                .iter()
                .enumerate()
                .all(|(offset, &letter)| segment[start + offset].has_initial(letter));
            if !matched {
                continue;
            }
            let quality = if start == 0 && letters.len() == segment.len() {
                PinyinQuality::Exact
            } else if start == 0 {
                PinyinQuality::Prefix
            } else {
                PinyinQuality::Substring
            };
            let end_unit = &segment[start + letters.len() - 1];
            best = better(
                best,
                PinyinSpan {
                    quality,
                    start: segment[start].byte_start,
                    end: end_unit.byte_end,
                },
            );
        }
    }
    best
}

pub(crate) fn name_pinyin_spans(name: &str, token: &str) -> Vec<PinyinSpan> {
    let mut spans = Vec::new();
    if let Some(span) = full_pinyin_match(name, token) {
        spans.push(span);
    }
    if let Some(span) = initials_match(name, token) {
        spans.push(span);
    }
    spans
}
