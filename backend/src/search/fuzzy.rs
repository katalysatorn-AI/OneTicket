//! Fuzzy matching of one search term against one piece of text. Both are
//! expected in lowercase. A better kind of match scores higher:
//!
//! - the whole text equals the term (100)
//! - the term starts the text (90) or starts a word in it (80)
//! - the term appears anywhere (60)
//! - a word, or the start of a word, is within a typo or two of the term
//!   (one for terms of 4+ characters, two for 8+): 45 / 35, less per typo
//! - in short fields only (names, titles), the term's letters appear in
//!   order close together from the start of a word, like "tkdsc" in
//!   "ticket description" (20)

/// How many typos (insertions, deletions, substitutions or swaps) a term of
/// this length may have.
fn max_typos(len: usize) -> usize {
    match len {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

/// Byte offset of the first place `term` starts a word in `text`, if any.
pub fn word_start(text: &str, term: &str) -> Option<usize> {
    text.match_indices(term)
        .map(|(i, _)| i)
        .find(|&i| i == 0 || !text[..i].chars().next_back().is_some_and(is_word_char))
}

/// The letters of `term` in order within `text`, starting at the start of a
/// word and spanning at most twice the term's length (plus two).
fn subsequence(text: &str, term: &str) -> bool {
    let term: Vec<char> = term.chars().collect();
    let limit = term.len() * 2 + 2;
    let text: Vec<char> = text.chars().collect();
    // Try each word starting with the first letter, so a loose early match
    // doesn't hide a tight one later.
    let word_starts = (0..text.len()).filter(|&i| text[i] == term[0] && (i == 0 || !is_word_char(text[i - 1])));
    word_starts.into_iter().any(|start| {
        let mut t = 0;
        for (i, &c) in text[start..].iter().enumerate() {
            if i >= limit {
                return false;
            }
            if c == term[t] {
                t += 1;
                if t == term.len() {
                    return true;
                }
            }
        }
        false
    })
}

/// The best typo match of `term` against the words of `text`.
fn typo_score(text: &str, term: &str) -> Option<u32> {
    let n = term.chars().count();
    let k = max_typos(n);
    if k == 0 {
        return None;
    }
    let mut best: Option<u32> = None;
    for word in text.split(|c: char| !is_word_char(c)).filter(|w| !w.is_empty()) {
        let wn = word.chars().count();
        if wn + k >= n && wn <= n + k {
            let d = strsim::damerau_levenshtein(word, term);
            if d <= k {
                best = best.max(Some(45 - 10 * d as u32));
            }
        }
        // The word being typed: compare with the start of a longer word.
        if wn > n {
            let prefix: String = word.chars().take(n).collect();
            let d = strsim::damerau_levenshtein(&prefix, term);
            if d <= k {
                best = best.max(Some(35 - 10 * d as u32));
            }
        }
    }
    best
}

/// How well `term` matches `text`, or None if it doesn't. `short` allows the
/// loose in-order-letters match, which would match almost anything in long
/// text.
pub fn score(text: &str, term: &str, short: bool) -> Option<u32> {
    if term.is_empty() {
        return Some(0);
    }
    if text == term {
        return Some(100);
    }
    if let Some(i) = word_start(text, term) {
        return Some(if i == 0 { 90 } else { 80 });
    }
    if text.contains(term) {
        return Some(60);
    }
    if let Some(s) = typo_score(text, term) {
        return Some(s);
    }
    if short && term.chars().count() >= 2 && subsequence(text, term) {
        return Some(20);
    }
    None
}

/// Like `score`, but only exact appearances count (for "quoted phrases").
pub fn score_exact(text: &str, phrase: &str) -> Option<u32> {
    if text == phrase {
        Some(100)
    } else if let Some(i) = word_start(text, phrase) {
        Some(if i == 0 { 90 } else { 80 })
    } else if text.contains(phrase) {
        Some(60)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn better_matches_score_higher() {
        let exact = score("printer", "printer", true).unwrap();
        let start = score("printer offline", "printer", true).unwrap();
        let word = score("office printer", "printer", true).unwrap();
        let inside = score("laserprinter", "printer", true).unwrap();
        let typo = score("office printer", "pritner", true).unwrap();
        let typing = score("office printer", "prinx", true).unwrap();
        let loose = score("ticket description", "tkdsc", true).unwrap();
        assert!(exact > start && start > word && word > inside && inside > typo && typo > typing && typing > loose);
    }

    #[test]
    fn typos_scale_with_length() {
        assert_eq!(score("blair", "blai", true), Some(90)); // a prefix, not a typo
        assert!(score("blair", "bliar", false).is_some()); // swap
        assert!(score("blair", "blari", false).is_some());
        assert!(score("cat", "cot", false).is_none()); // too short for typos
        assert!(score("authentication", "authentcation", false).is_some());
        assert!(score("authentication", "authxntcation", false).is_some()); // two typos, long word
    }

    #[test]
    fn loose_matching_only_in_short_fields() {
        assert!(score("ticket description", "tkdsc", true).is_some());
        assert!(score("ticket description", "tkdsc", false).is_none());
        // Letters spread too far apart, or not from the start of a word, don't count.
        assert!(score("a long title with b somewhere and c", "abc", true).is_none());
        assert!(score("network engineer", "toner", true).is_none());
    }

    #[test]
    fn phrases_are_exact() {
        assert!(score_exact("the vpn is down again", "is down").is_some());
        assert!(score_exact("the vpn is dwn again", "is down").is_none());
    }

    #[test]
    fn word_starts() {
        assert_eq!(word_start("re-install", "install"), Some(3));
        assert_eq!(word_start("reinstall", "install"), None);
    }
}
