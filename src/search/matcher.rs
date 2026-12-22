use crate::text;
use std::{borrow::Cow, ops::Range};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub struct Matcher(Vec<Term>);
struct Term {
    negative: bool,
    sensitive: bool,
    initials: bool,
    needle: String,
    glob: Option<Vec<char>>,
}

fn initial(c: char) -> char {
    const TABLE: [char; 19] = [
        'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ',
        'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
    ];
    if ('가'..='힣').contains(&c) {
        TABLE[(c as usize - '가' as usize) / 588]
    } else {
        c
    }
}

// 마지막 별표가 소비하는 구간만 늘려 가며 재귀 없이 전체 문자열을 비교한다.
fn glob(pattern: &[char], s: &str) -> bool {
    let (mut i, mut j) = (0, 0);
    let mut star = None;
    while j < s.len() {
        let c = s[j..].chars().next().unwrap();
        match pattern.get(i) {
            Some('*') => {
                i += 1;
                star = Some((i, j));
            }
            Some(&p) if p == '?' || p == c => {
                i += 1;
                j += c.len_utf8();
            }
            _ => {
                let Some((next, start)) = star else {
                    return false;
                };
                i = next;
                j = start + s[start..].chars().next().unwrap().len_utf8();
                star = Some((i, j));
            }
        }
    }
    pattern[i..].iter().all(|&c| c == '*')
}

impl Term {
    fn transform<'a>(&self, s: &'a str) -> Cow<'a, str> {
        if self.initials && !s.is_ascii() {
            Cow::Owned(s.chars().map(initial).collect())
        } else if !self.sensitive && s.chars().any(char::is_uppercase) {
            Cow::Owned(s.to_lowercase())
        } else {
            Cow::Borrowed(s)
        }
    }
    fn matches(&self, s: &str) -> bool {
        let value = self.transform(s);
        self.glob
            .as_ref()
            .map_or_else(|| value.contains(&self.needle), |p| glob(p, &value))
    }
}
impl Matcher {
    pub fn new(query: &str) -> Self {
        Self(
            text::nfc(query)
                .split_whitespace()
                .map(|word| {
                    let negative = word.starts_with('!') && word != "!";
                    let word = if negative { &word[1..] } else { word };
                    let sensitive = word.bytes().any(|b| b.is_ascii_uppercase());
                    let initials = word.chars().all(|c| ('ㄱ'..='ㅎ').contains(&c));
                    let needle = if sensitive {
                        word.into()
                    } else {
                        word.to_lowercase()
                    };
                    let glob = needle
                        .contains(['*', '?'])
                        .then(|| needle.chars().collect());
                    Term {
                        negative,
                        sensitive,
                        initials,
                        needle,
                        glob,
                    }
                })
                .collect(),
        )
    }
    pub fn is_match(&self, s: &str) -> bool {
        if s.is_ascii() || unicode_normalization::is_nfc(s) {
            self.matches_nfc(s)
        } else {
            self.matches_nfc(&text::nfc(s))
        }
    }
    pub(crate) fn matches_nfc(&self, s: &str) -> bool {
        self.0.iter().all(|t| t.matches(s) != t.negative)
    }
    // 긴 줄 전체에 대한 강조 구간 벡터를 만들지 않고 첫 일치만 찾는다.
    pub(crate) fn anchor(&self, s: &str) -> usize {
        let pos = self
            .0
            .iter()
            .filter(|t| !t.negative)
            .filter_map(|t| {
                let needle = t.needle.split(['*', '?']).find(|v| !v.is_empty())?;
                let transformed = t.transform(s);
                let at = transformed.find(needle)?;
                if s.is_ascii() || t.initials || matches!(transformed, Cow::Borrowed(_)) {
                    return Some(at);
                }
                let mut index = 0;
                s.char_indices().find_map(|(offset, c)| {
                    index += c.to_lowercase().map(char::len_utf8).sum::<usize>();
                    (index > at).then_some(offset)
                })
            })
            .min()
            .unwrap_or(0);
        if s.is_ascii() {
            pos
        } else {
            s[..pos]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        }
    }
    pub fn highlight(&self, s: &str) -> Vec<Range<usize>> {
        if !self.is_match(s) {
            return vec![];
        }
        self.highlight_fragment(s)
    }
    // 전체 줄의 일치를 이미 확인한 경우 잘린 문맥 안에서 보이는 항만 강조한다.
    pub(crate) fn highlight_fragment(&self, s: &str) -> Vec<Range<usize>> {
        let mut ranges: Vec<Range<usize>> = vec![];
        for t in self.0.iter().filter(|t| !t.negative) {
            if t.glob.is_some() {
                ranges.push(0..s.len());
                break;
            }
            // 정규화나 초성 변환으로 바이트 수가 달라져도 원문 자소 경계로 복원한다.
            let mut offsets = vec![(0, 0)];
            let mut value = String::new();
            for (pos, g) in s.grapheme_indices(true) {
                value.push_str(&t.transform(&text::nfc(g)));
                offsets.push((value.len(), pos + g.len()));
            }
            for (at, m) in value.match_indices(&t.needle) {
                let left = offsets.partition_point(|v| v.0 <= at) - 1;
                let right = offsets.partition_point(|v| v.0 < at + m.len());
                ranges.push(offsets[left].1..offsets[right].1);
            }
        }
        ranges.sort_by_key(|r| r.start);
        let mut merged: Vec<Range<usize>> = vec![];
        for range in ranges {
            if let Some(last) = merged.last_mut()
                && last.end >= range.start
            {
                last.end = last.end.max(range.end)
            } else {
                merged.push(range)
            }
        }
        merged
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contract() {
        for (query, s, expected) in [
            ("보고", "2026 보고서.txt", true),
            ("ㅂㄱㅅ", "보고서.txt", true),
            ("ㅂㄱㅅ", "분기보고서", true),
            ("ㄲ", "꽃", true),
            ("ㄱ", "꽃", false),
            ("README", "readme.md", false),
            ("readme", "README.md", true),
            ("*.rs", "main.rs", true),
            ("*.rs", "x.rsx", false),
            ("보고 !초안", "보고서.txt", true),
            ("보고 !초안", "보고서_초안.txt", false),
            ("한", "한", true),
            ("", "아무거나", true),
            ("a?c", "a한c", true),
            ("a*?c", "ac", false),
            ("!*.rs", "main.rs", false),
        ] {
            assert_eq!(Matcher::new(query).is_match(s), expected, "{query} / {s}")
        }
    }
    #[test]
    fn original_boundaries() {
        let s = "a한👩‍💻";
        assert_eq!(
            Matcher::new("ㅎ 👩").highlight(s),
            std::iter::once(1..s.len()).collect::<Vec<_>>()
        );
        assert_eq!(
            Matcher::new("한").highlight(s),
            std::iter::once(1..10).collect::<Vec<_>>()
        );
    }
}
