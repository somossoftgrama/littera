//! Keyboard hints: find URLs, paths, hashes and IPs in the visible rows and
//! label them so they can be copied, opened or selected without a mouse.
//!
//! Pure logic over `Terminal`; the scanner works on characters and maps them
//! back to cell columns so wide characters are handled without extra
//! dependencies.

use littera_select::Point;
use littera_vt::Terminal;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HintKind {
    Url,
    Path,
    Hash,
    Ip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintAction {
    Copy,
    Open,
    Select,
}

/// A hint span. Both points are absolute (history first) and inclusive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub start: Point,
    pub end: Point,
    pub text: String,
    pub label: String,
    pub kind: HintKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HintPress {
    /// More characters are needed; indices into the hint list that still match.
    Pending(Vec<usize>),
    /// One hint left: act on it.
    Done(usize),
    /// No hint matches what was typed.
    None,
}

pub const DEFAULT_ALPHABET: &str = "jfkdlsahgurieowpq";

const MAX_HINTS: usize = 200;

/// Scan the visible rows `[first_line, first_line + rows)` for hints.
pub fn scan(
    term: &Terminal,
    first_line: usize,
    rows: usize,
    alphabet: &str,
    kinds: &[HintKind],
) -> Vec<Hint> {
    let alpha = if alphabet.is_empty() {
        DEFAULT_ALPHABET
    } else {
        alphabet
    };
    let mut out: Vec<Hint> = Vec::new();

    if kinds.is_empty() || rows == 0 {
        return out;
    }

    for line in first_line..first_line.saturating_add(rows) {
        if out.len() >= MAX_HINTS {
            break;
        }
        let Some(row) = term.row_abs(line) else {
            continue;
        };

        let raw_text = term.row_text(row);
        let chars: Vec<char> = raw_text.chars().collect();
        if chars.is_empty() {
            continue;
        }

        // Map every character of row_text to the inclusive cell-column range
        // it occupies. Continuation cells advance columns but add no text.
        let mut meta: Vec<(usize, usize)> = Vec::with_capacity(chars.len());
        for (col, cell) in row.cells.iter().enumerate() {
            if cell.is_continuation() {
                continue;
            }
            let extra = match term.cluster_str(cell.cluster) {
                Some(s) => s.chars().count(),
                None => 1,
            };
            let mut width = 1;
            let mut k = col + 1;
            while k < row.cells.len() && row.cells[k].is_continuation() {
                width += 1;
                k += 1;
            }
            for _ in 0..extra {
                if meta.len() < chars.len() {
                    meta.push((col, col + width - 1));
                }
            }
        }
        while meta.len() < chars.len() {
            let col = meta.last().map(|m| m.1 + 1).unwrap_or(0);
            meta.push((col, col));
        }

        let spans = detect_spans(&chars);
        let mut selected: Vec<(Span, HintKind)> = spans
            .into_iter()
            .filter(|(_, kind)| kinds.contains(kind))
            .collect();
        // Order within the row by starting column (character order follows
        // cell columns monotonically).
        selected.sort_by(|a, b| a.0.start.cmp(&b.0.start).then(a.0.end.cmp(&b.0.end)));

        for (span, kind) in selected {
            if out.len() >= MAX_HINTS {
                break;
            }
            let (sc, ec) = (meta[span.start], meta[span.end]);
            let text: String = chars[span.start..=span.end].iter().collect();
            out.push(Hint {
                start: Point { line, col: sc.0 },
                end: Point { line, col: ec.1 },
                text,
                label: String::new(),
                kind,
            });
        }
    }

    let total = out.len();
    for (i, hint) in out.iter_mut().enumerate() {
        hint.label = label_for_total(i, total, alpha);
    }
    out
}

/// Advance the label filter with one typed character.
pub fn press(hints: &[Hint], typed: &str) -> HintPress {
    if typed.is_empty() {
        return HintPress::Pending((0..hints.len()).collect());
    }
    let want: Vec<char> = typed.chars().flat_map(|c| c.to_lowercase()).collect();
    let typed_len = typed.chars().count();
    let mut matches: Vec<usize> = Vec::new();
    for (i, hint) in hints.iter().enumerate() {
        let label: Vec<char> = hint.label.chars().flat_map(|c| c.to_lowercase()).collect();
        if label.len() >= want.len() && label[..want.len()] == want[..] {
            matches.push(i);
        }
    }
    match matches.len() {
        0 => HintPress::None,
        1 => {
            let idx = matches[0];
            let label_len = hints[idx].label.chars().count();
            if typed_len >= label_len {
                HintPress::Done(idx)
            } else {
                HintPress::Pending(vec![idx])
            }
        }
        _ => HintPress::Pending(matches),
    }
}

/// Uniform-length label for `index` out of `total` hints so no label is ever
/// a prefix of another (e.g. with 18 hints on a 17-char alphabet, every label
/// has 2 characters instead of mixing `f` and `fj`).
pub fn label_for_total(index: usize, total: usize, alphabet: &str) -> String {
    let alpha = if alphabet.is_empty() {
        DEFAULT_ALPHABET
    } else {
        alphabet
    };
    let a: Vec<char> = alpha.chars().collect();
    let n = a.len();
    if n == 0 {
        return String::new();
    }
    let width = if total <= n {
        1
    } else if total <= n.saturating_mul(n) {
        2
    } else {
        3
    };
    let mut digits = vec![a[0]; width];
    let mut rem = index;
    for slot in digits.iter_mut().rev() {
        *slot = a[rem % n];
        rem /= n;
    }
    digits.into_iter().collect()
}

/// Label for a hint index: one or two characters from the alphabet.
pub fn label_for(index: usize, alphabet: &str) -> String {
    let alpha = if alphabet.is_empty() {
        DEFAULT_ALPHABET
    } else {
        alphabet
    };
    let a: Vec<char> = alpha.chars().collect();
    let n = a.len();
    if n == 0 {
        return String::new();
    }
    if index < n {
        return a[index].to_string();
    }
    let n2 = n.saturating_mul(n);
    if index < n2 {
        let hi = (index / n) % n;
        let lo = index % n;
        let mut s = String::new();
        s.push(a[hi]);
        s.push(a[lo]);
        return s;
    }
    let hi = (index / n2) % n;
    let mid = (index / n) % n;
    let lo = index % n;
    let mut s = String::new();
    s.push(a[hi]);
    s.push(a[mid]);
    s.push(a[lo]);
    s
}

// ---------------------------------------------------------------- detection

#[derive(Clone, Copy, Debug)]
struct Span {
    start: usize,
    end: usize,
}

fn overlaps(a: Span, b: Span) -> bool {
    a.start <= b.end && b.start <= a.end
}

/// Detect every kind on a row and resolve overlaps by fixed priority:
/// URL, path, IP, hash. The resulting spans are later filtered by the
/// requested kinds.
fn detect_spans(chars: &[char]) -> Vec<(Span, HintKind)> {
    let tiers: [(HintKind, Vec<Span>); 4] = [
        (HintKind::Url, find_urls(chars)),
        (HintKind::Path, find_paths(chars)),
        (HintKind::Ip, find_ips(chars)),
        (HintKind::Hash, find_hashes(chars)),
    ];

    let mut occupied: Vec<Span> = Vec::new();
    let mut found: Vec<(Span, HintKind)> = Vec::new();
    for (kind, mut spans) in tiers {
        spans.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
        for sp in spans {
            if occupied.iter().any(|o| overlaps(*o, sp)) {
                continue;
            }
            occupied.push(sp);
            found.push((sp, kind));
        }
    }
    found
}

fn matches_ci(chars: &[char], at: usize, pat: &str) -> bool {
    let mut i = at;
    for p in pat.chars() {
        if i >= chars.len() {
            return false;
        }
        if !chars[i].eq_ignore_ascii_case(&p) {
            return false;
        }
        i += 1;
    }
    true
}

fn find_urls(chars: &[char]) -> Vec<Span> {
    const SCHEMES: [&str; 5] = ["https://", "http://", "ftp://", "file://", "mailto:"];
    let mut out = Vec::new();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let prev_alnum = i > 0 && chars[i - 1].is_alphanumeric();
        if prev_alnum {
            i += 1;
            continue;
        }

        let mut prefix_len: Option<usize> = None;
        for scheme in SCHEMES {
            if matches_ci(chars, i, scheme) {
                prefix_len = Some(scheme.chars().count());
                break;
            }
        }
        if prefix_len.is_none() && matches_ci(chars, i, "www.") {
            // www. must be followed by a host character.
            if i + 4 < len && chars[i + 4].is_alphanumeric() {
                prefix_len = Some(4);
            }
        }

        let Some(plen) = prefix_len else {
            i += 1;
            continue;
        };

        let content_start = i + plen;
        let mut j = content_start;
        while j < len && !is_url_stop(chars[j]) {
            j += 1;
        }
        j = trim_url_end(chars, content_start, j);
        let content = &chars[content_start..j];
        if !content.is_empty() && content.iter().any(|c| c.is_alphanumeric()) {
            out.push(Span {
                start: i,
                end: j - 1,
            });
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

fn is_url_stop(c: char) -> bool {
    c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '\'' | '`')
}

fn trim_url_end(chars: &[char], content_start: usize, mut end: usize) -> usize {
    while end > content_start {
        let c = chars[end - 1];
        match c {
            '.' | ',' | ';' | ':' | '>' | '"' | '\'' | '`' => end -= 1,
            ')' => {
                if count_char(chars, content_start, end, ')')
                    > count_char(chars, content_start, end, '(')
                {
                    end -= 1;
                } else {
                    break;
                }
            }
            ']' => {
                if count_char(chars, content_start, end, ']')
                    > count_char(chars, content_start, end, '[')
                {
                    end -= 1;
                } else {
                    break;
                }
            }
            '}' => {
                if count_char(chars, content_start, end, '}')
                    > count_char(chars, content_start, end, '{')
                {
                    end -= 1;
                } else {
                    break;
                }
            }
            _ => break,
        }
    }
    end
}

fn count_char(chars: &[char], from: usize, to: usize, needle: char) -> usize {
    chars[from..to].iter().filter(|&&c| c == needle).count()
}

fn find_paths(chars: &[char]) -> Vec<Span> {
    let mut out = Vec::new();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let Some(plen) = path_prefix(chars, i) else {
            i += 1;
            continue;
        };
        let content_start = i + plen;
        let mut j = content_start;
        while j < len && !is_url_stop(chars[j]) {
            j += 1;
        }
        j = trim_path_end(chars, content_start, j);
        let content = &chars[content_start..j];
        let has_sep = chars[i..j].iter().any(|&c| c == '/' || c == '\\');
        if !content.is_empty() && has_sep {
            out.push(Span {
                start: i,
                end: j - 1,
            });
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// Return the prefix length when a path can start at `i`.
fn path_prefix(chars: &[char], i: usize) -> Option<usize> {
    let c = chars[i];
    let prev = if i > 0 { Some(chars[i - 1]) } else { None };
    let blocked_prev = |p: char| p.is_alphanumeric() || matches!(p, '/' | '\\' | '~' | '.');
    if prev.is_some_and(blocked_prev) {
        return None;
    }
    if c == '/' {
        return Some(1);
    }
    if c == '~' && chars.get(i + 1) == Some(&'/') {
        return Some(2);
    }
    if c.is_ascii_alphabetic()
        && chars.get(i + 1) == Some(&':')
        && matches!(chars.get(i + 2), Some('\\') | Some('/'))
    {
        return Some(3);
    }
    None
}

fn trim_path_end(chars: &[char], content_start: usize, mut end: usize) -> usize {
    while end > content_start {
        let c = chars[end - 1];
        match c {
            '.' | ',' | ';' | ':' | '>' | '"' | '\'' | '`' => end -= 1,
            ')' => {
                if count_char(chars, content_start, end, ')')
                    > count_char(chars, content_start, end, '(')
                {
                    end -= 1;
                } else {
                    break;
                }
            }
            ']' => {
                if count_char(chars, content_start, end, ']')
                    > count_char(chars, content_start, end, '[')
                {
                    end -= 1;
                } else {
                    break;
                }
            }
            '}' => {
                if count_char(chars, content_start, end, '}')
                    > count_char(chars, content_start, end, '{')
                {
                    end -= 1;
                } else {
                    break;
                }
            }
            _ => break,
        }
    }
    end
}

fn find_ips(chars: &[char]) -> Vec<Span> {
    let mut out = Vec::new();
    let len = chars.len();
    let mut i = 0;
    while i < len {
        if chars[i].is_ascii_digit() && ip_boundary_before(chars, i) {
            if let Some(end) = parse_ipv4(chars, i) {
                out.push(Span { start: i, end });
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn ip_boundary_before(chars: &[char], i: usize) -> bool {
    if i == 0 {
        return true;
    }
    let p = chars[i - 1];
    !p.is_alphanumeric() && p != '.' && p != '_'
}

/// Parse `a.b.c.d` (and optional `:port`) at `start`; returns the last char
/// index of the span.
fn parse_ipv4(chars: &[char], start: usize) -> Option<usize> {
    let len = chars.len();
    let mut pos = start;
    for octet_idx in 0..4 {
        let digit_start = pos;
        while pos < len && chars[pos].is_ascii_digit() {
            pos += 1;
        }
        let digits = pos - digit_start;
        if digits == 0 || digits > 3 {
            return None;
        }
        let mut value: u32 = 0;
        for &d in &chars[digit_start..pos] {
            value = value * 10 + (d as u32 - '0' as u32);
        }
        if value > 255 {
            return None;
        }
        if octet_idx < 3 {
            if pos >= len || chars[pos] != '.' {
                return None;
            }
            pos += 1;
        }
    }
    let ip_end = pos - 1;
    // Reject if the address continues as a larger number/word or another
    // dotted component.
    if pos < len {
        let n = chars[pos];
        if n.is_alphanumeric()
            || (n == '.' && chars.get(pos + 1).is_some_and(|c| c.is_ascii_digit()))
        {
            return None;
        }
    }
    // Optional :port.
    if pos < len && chars[pos] == ':' && chars.get(pos + 1).is_some_and(|c| c.is_ascii_digit()) {
        let port_start = pos + 1;
        let mut p = port_start;
        while p < len && chars[p].is_ascii_digit() {
            p += 1;
        }
        let port_digits = p - port_start;
        if port_digits <= 5 {
            let mut port: u32 = 0;
            for &d in &chars[port_start..p] {
                port = port * 10 + (d as u32 - '0' as u32);
            }
            if port <= 65535 {
                let after_ok = p >= len
                    || (!chars[p].is_alphanumeric()
                        && !(chars[p] == '.'
                            && chars.get(p + 1).is_some_and(|c| c.is_ascii_digit())));
                if after_ok {
                    return Some(p - 1);
                }
            }
        }
    }
    Some(ip_end)
}

fn find_hashes(chars: &[char]) -> Vec<Span> {
    let mut out = Vec::new();
    let len = chars.len();
    let mut i = 0;
    while i < len {
        if is_hex(chars[i]) {
            let start = i;
            while i < len && is_hex(chars[i]) {
                i += 1;
            }
            let token = &chars[start..i];
            let before_ok = start == 0 || !chars[start - 1].is_alphanumeric();
            let after_ok = i == len || !chars[i].is_alphanumeric();
            let has_letter = token.iter().any(|c| c.is_ascii_alphabetic());
            if (7..=40).contains(&token.len()) && before_ok && after_ok && has_letter {
                out.push(Span { start, end: i - 1 });
            }
        } else {
            i += 1;
        }
    }
    out
}

fn is_hex(c: char) -> bool {
    c.is_ascii_hexdigit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_alphabet_is_non_empty() {
        assert!(!DEFAULT_ALPHABET.is_empty());
    }
}
