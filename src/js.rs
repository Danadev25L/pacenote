//! Small helpers that count and cut texts the way JavaScript does.
//!
//! Version 1 was written in JavaScript, and what it has remembered must still fit. JavaScript counts
//! in UTF-16 units, so a limit of 60 means 60 of those, not 60 bytes and not 60 letters.

use regex::Regex;
use std::borrow::Cow;
use std::fmt::Write;

/// `text.length`
pub fn len(s: &str) -> usize {
    if s.is_ascii() { s.len() } else { s.encode_utf16().count() }
}

/// The byte where the UTF-16 unit number `at` begins. In the middle of a sign it is the byte after it.
fn byte(s: &str, at: usize) -> usize {
    if s.is_ascii() {
        return at.min(s.len());
    }
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n >= at {
            return i;
        }
        n += c.len_utf16();
    }
    s.len()
}

/// `text.slice(from, to)` for numbers from 0 on
pub fn slice(s: &str, from: usize, to: usize) -> &str {
    let (a, b) = (byte(s, from), byte(s, to));
    if a < b { &s[a..b] } else { "" }
}

/// What counts as a space in JavaScript, for `trim` and `\s`
pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

/// `text.trim()`
pub fn trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `text.trimEnd()`
pub fn trim_end(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

/// `text.replace(/\s+/g, ' ').trim()`: one space where there were several, also instead of line ends
pub fn spaced(s: &str) -> String {
    s.split(is_space).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")
}

/// `text.replace(/\s+/g, ' ')`: the same, but a space at the beginning or the end stays
pub fn narrow(s: &str) -> String {
    let mut was = false;
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let space = is_space(c);
        if !(space && was) {
            out.push(if space { ' ' } else { c });
        }
        was = space;
    }
    out
}

/// Puts values with the same key together. The keys stay in the order in which they came first, as in a `Map`.
pub fn grouped<K: Eq + std::hash::Hash + Clone, V>(all: impl IntoIterator<Item = (K, V)>) -> Vec<(K, Vec<V>)> {
    let mut place = std::collections::HashMap::new();
    let mut out: Vec<(K, Vec<V>)> = Vec::new();
    for (key, value) in all {
        let at = *place.entry(key).or_insert_with_key(|key| {
            out.push((key.clone(), vec![]));
            out.len() - 1
        });
        out[at].1.push(value);
    }
    out
}

/// JavaScript sees an emoji as two signs. For patterns that count signs, such as `.{0,30}`, this writes two in its place.
pub fn units(s: &str) -> Cow<'_, str> {
    if s.chars().all(|c| c.len_utf16() == 1) {
        return s.into();
    }
    s.chars().flat_map(|c| std::iter::repeat_n(if c.len_utf16() == 1 { c } else { '\u{e000}' }, c.len_utf16())).collect::<String>().into()
}

fn percent(s: &str, keep: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || (b.is_ascii() && keep.contains(b as char)) {
            out.push(b as char)
        } else {
            _ = write!(out, "%{b:02X}")
        }
    }
    out
}

/// `encodeURIComponent(text)`
pub fn encode_part(s: &str) -> String {
    percent(s, "-_.!~*'()")
}

/// `encodeURI(text)`
pub fn encode_uri(s: &str) -> String {
    percent(s, "-_.!~*'();/?:@&=+$,#")
}

/// `decodeURIComponent(text)`, or nothing where JavaScript would throw an error
pub fn decode_part(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s.as_bytes();
    while let [b, more @ ..] = rest {
        rest = more;
        if *b != b'%' {
            out.push(*b);
            continue;
        }
        let digit = |k: usize| more.get(k).and_then(|x| (*x as char).to_digit(16));
        out.push((digit(0)? * 16 + digit(1)?) as u8);
        rest = &more[2..];
    }
    String::from_utf8(out).ok()
}

/// `Math.round(x)`: a half goes up, also below zero
pub fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `x.toFixed(digits)`: a tie goes up, where Rust would take the even one
pub fn fixed(x: f64, digits: usize) -> String {
    let near = format!("{x:.digits$}");
    let long = format!("{:.*}", digits + 30, x.abs());
    let tie = long.len() > 31 && long[long.len() - 30..].starts_with('5') && long[long.len() - 29..].bytes().all(|b| b == b'0');
    if !tie {
        return near;
    }
    let step = 10f64.powi(-(digits as i32));
    format!("{:.digits$}", x.signum() * (x.abs() + step / 4.0))
}

/// `date.toISOString()`: 2026-12-31T01:02:03.456Z
pub fn iso(time: std::time::SystemTime) -> String {
    let ms = time.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let (days, rest) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    let (y, m, d) = crate::dates::civil(days);
    let (seconds, ms) = (rest / 1000, rest % 1000);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{ms:03}Z", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

/// Shortens a text to `n` signs, with a sign that something is missing
pub fn cut(s: &str, n: usize) -> String {
    if len(s) > n { format!("{}…", trim_end(slice(s, 0, n - 1))) } else { s.to_string() }
}

/// Without the signs that would steer a terminal or turn the direction of a text
pub fn tame(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut was = false;
    for c in s.chars() {
        let bad = matches!(c, '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        if !bad {
            out.push(c);
        } else if !was {
            out.push(' ');
        }
        was = bad;
    }
    out
}

/// `Number(text)`: an empty text is 0, "0x10" is 16, and a text that is no number is `NAN`.
pub fn to_number(text: &str) -> f64 {
    let t = trim(text);
    let whole = |digits: &str, base| {
        if digits.starts_with('+') { f64::NAN } else { u128::from_str_radix(digits, base).map_or(f64::NAN, |n| n as f64) }
    };
    match (t, t.get(..2)) {
        ("", _) => 0.0,
        ("Infinity" | "+Infinity", _) => f64::INFINITY,
        ("-Infinity", _) => f64::NEG_INFINITY,
        (_, Some("0x" | "0X")) => whole(&t[2..], 16),
        (_, Some("0o" | "0O")) => whole(&t[2..], 8),
        (_, Some("0b" | "0B")) => whole(&t[2..], 2),
        // Rust would also read words such as "inf".
        _ if t.bytes().any(|b| !b"0123456789.eE+-".contains(&b)) => f64::NAN,
        _ => t.parse().unwrap_or(f64::NAN),
    }
}

/// A number as JavaScript writes it into a text: 1, 0.25, 1e+21
pub fn number(x: f64) -> String {
    let size = x.abs();
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if x == 0.0 || x.is_nan() || (1e-6..1e21).contains(&size) {
        return if x == 0.0 { "0".to_string() } else { x.to_string() };
    }
    let s = format!("{x:e}");
    if size > 1.0 { s.replace('e', "e+") } else { s }
}

/// `JSON.stringify(v, null, step)`, without a `step` in one line. serde alone writes 1.0 where JavaScript writes 1.
pub fn json(v: &serde_json::Value, step: &str) -> String {
    let mut out = String::new();
    put(v, step, if step.is_empty() { "" } else { "\n" }, &mut out);
    out
}

/// `edge` is what stands in front of a new line.
fn put(v: &serde_json::Value, step: &str, edge: &str, out: &mut String) {
    use serde_json::Value;
    let inner = format!("{edge}{step}");
    match v {
        Value::Number(n) if n.is_f64() => out.push_str(&number(n.as_f64().unwrap_or_default())),
        Value::Array(all) if !all.is_empty() => {
            for (k, x) in all.iter().enumerate() {
                out.push_str(if k == 0 { "[" } else { "," });
                out.push_str(&inner);
                put(x, step, &inner, out);
            }
            _ = write!(out, "{edge}]");
        }
        Value::Object(all) if !all.is_empty() => {
            for (k, (name, x)) in all.iter().enumerate() {
                let gap = if step.is_empty() { "" } else { " " };
                _ = write!(out, "{}{inner}{}:{gap}", if k == 0 { "{" } else { "," }, Value::from(name.as_str()));
                put(x, step, &inner, out);
            }
            _ = write!(out, "{edge}}}");
        }
        _ => _ = write!(out, "{v}"),
    }
}

/// A regular expression as it stands in version 1, made to mean the same here: `re(r"^\d+\s*(am|pm)\b", "i")`.
///
/// In JavaScript `\d \w \b` know only ASCII, `\s` also means NBSP and BOM, `.` stops at four kinds of line ends, and
/// `i` compares only simple pairs of letters. `flags` are the letters behind the expression, `g` and `y` say nothing here.
/// In the text that replaces a match, `$1` before a letter or a digit has to be written `${1}`.
pub fn re(pattern: &str, flags: &str) -> Regex {
    Regex::new(&translated(pattern, flags, r"(?-u:\b)")).expect("a pattern of version 1")
}

/// The same for expressions with look-ahead, look-behind or back references. They are slower.
pub fn fancy(pattern: &str, flags: &str) -> fancy_regex::Regex {
    try_fancy(pattern, flags).expect("a pattern of version 1")
}

/// The same for an expression that is made from the text of a page. Nothing if it is too big.
pub fn try_fancy(pattern: &str, flags: &str) -> Option<fancy_regex::Regex> {
    // This crate knows no ASCII-only `\b`, so it is written out.
    let edge = r"(?:(?<![0-9A-Za-z_])(?=[0-9A-Za-z_])|(?<=[0-9A-Za-z_])(?![0-9A-Za-z_]))";
    fancy_regex::Regex::new(&translated(pattern, flags, edge)).ok()
}

const DIGIT: &str = "0-9";
const WORD: &str = "0-9A-Za-z_";
const ANY: &str = r"[\x00-\x{10ffff}]";
const SPACE: &str = r"\t-\r \x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff}";

/// What one sign, or one `\` with what belongs to it, means in a pattern
enum Piece {
    One(char),
    /// signs for a class, and whether all others are meant
    Set(&'static str, bool),
    /// `\b`
    Edge,
    /// is written the same way in Rust
    Raw(String),
}

/// `edge` is what stands for `\b`.
fn translated(pattern: &str, flags: &str, edge: &str) -> String {
    let p: Vec<char> = pattern.chars().collect();
    let has = |flag| flags.contains(flag);
    let pairs = has('i') && !has('u');
    let mut out = String::new();
    if has('i') && has('u') {
        out.push_str("(?i)");
    }
    if has('m') {
        out.push_str("(?m)");
    }
    let mut k = 0;
    while k < p.len() {
        let c = p[k];
        match c {
            '\\' => match piece(&p, &mut k, false) {
                Piece::One(c) => one(c, pairs, &mut out),
                Piece::Set(set, not) => _ = write!(out, "[{}{set}]", if not { "^" } else { "" }),
                Piece::Edge => out.push_str(edge),
                Piece::Raw(s) => out.push_str(&s),
            },
            '[' => out.push_str(&class(&p, &mut k, pairs)),
            '.' => {
                out.push_str(if has('s') { ANY } else { r"[^\n\r\x{2028}\x{2029}]" });
                k += 1;
            }
            // Three dots in curly brackets are a number of times, anything else is a bracket.
            '{' => {
                let end = p[k..].iter().position(|c| *c == '}').map_or(k, |n| k + n);
                let times = end > k + 1 && p[k + 1].is_ascii_digit() && p[k + 1..end].iter().all(|c| c.is_ascii_digit() || *c == ',');
                if times {
                    out.extend(&p[k..=end])
                } else {
                    out.push_str(r"\{")
                }
                k = if times { end + 1 } else { k + 1 };
            }
            '(' if p[k + 1..].starts_with(&['?', '-', 'i', ':']) => {
                out.push_str("(?-i:");
                k += 5;
            }
            '(' if p[k + 1..].starts_with(&['?', '<']) && !matches!(p.get(k + 3), Some('=' | '!')) => {
                let end = p[k..].iter().position(|c| *c == '>').map_or(k, |n| k + n);
                out.extend(&p[k..=end]);
                k = end + 1;
            }
            '(' | ')' | '|' | '*' | '+' | '?' | '^' | '$' => {
                out.push(c);
                k += 1;
            }
            _ => {
                one(c, pairs, &mut out);
                k += 1;
            }
        }
    }
    out
}

/// Reads one sign, `k` moves behind it.
fn piece(p: &[char], k: &mut usize, inside: bool) -> Piece {
    let c = p[*k];
    *k += 1;
    if c != '\\' {
        return Piece::One(c);
    }
    let c = p[*k];
    *k += 1;
    let hex = |from: usize, to: usize| u32::from_str_radix(&p[from..to].iter().collect::<String>(), 16).ok();
    Piece::One(match c {
        'd' | 'D' => return Piece::Set(DIGIT, c == 'D'),
        'w' | 'W' => return Piece::Set(WORD, c == 'W'),
        's' | 'S' => return Piece::Set(SPACE, c == 'S'),
        'b' if inside => '\u{8}',
        'b' => return Piece::Edge,
        'p' | 'P' | 'k' => {
            let end = p[*k..].iter().position(|c| matches!(c, '}' | '>')).map_or(*k, |n| *k + n + 1);
            let name: String = p[*k..end].iter().collect();
            *k = end;
            return Piece::Raw(format!(r"\{c}{name}"));
        }
        '1'..='9' if !inside => return Piece::Raw(format!(r"\{c}")),
        '0' => '\0',
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        'f' => '\u{c}',
        'v' => '\u{b}',
        'x' => {
            *k += 2;
            hex(*k - 2, *k).and_then(char::from_u32).expect("two digits behind \\x")
        }
        'u' => {
            let open = p[*k] == '{';
            let from = if open { *k + 1 } else { *k };
            let to = if open { p[from..].iter().position(|c| *c == '}').map_or(from, |n| from + n) } else { from + 4 };
            *k = if open { to + 1 } else { to };
            hex(from, to).and_then(char::from_u32).expect("a whole sign behind \\u")
        }
        _ => c,
    })
}

/// The other case of a letter, the way JavaScript pairs them without the flag `u`
fn twin(c: char) -> Option<char> {
    if c.is_ascii() {
        return c.is_ascii_alphabetic().then_some((c as u8 ^ 0x20) as char);
    }
    let mut other = if c.is_lowercase() { c.to_uppercase().collect::<Vec<_>>() } else { c.to_lowercase().collect() };
    let o = other.pop()?;
    (other.is_empty() && o != c && !o.is_ascii()).then_some(o)
}

fn one(c: char, pairs: bool, out: &mut String) {
    if let Some(o) = twin(c).filter(|_| pairs) {
        _ = write!(out, "[{c}{o}]");
        return;
    }
    if r"\.+*?()|[]{}^$#&-~".contains(c) {
        out.push('\\');
    }
    out.push(c);
}

/// Everything from `[` to `]`
fn class(p: &[char], k: &mut usize, pairs: bool) -> String {
    let put = |c: char, out: &mut String| {
        if r"[]\^-&~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    };
    *k += 1;
    let not = p[*k] == '^';
    if not {
        *k += 1;
    }
    let mut out = String::new();
    while p[*k] != ']' {
        let from = match piece(p, k, true) {
            Piece::One(c) => c,
            Piece::Set(set, not) => {
                if not {
                    _ = write!(out, "[^{set}]")
                } else {
                    out.push_str(set)
                }
                continue;
            }
            Piece::Raw(s) => {
                out.push_str(&s);
                continue;
            }
            Piece::Edge => continue,
        };
        let mut to = from;
        if p[*k] == '-' && p[*k + 1] != ']' {
            let back = *k;
            *k += 1;
            match piece(p, k, true) {
                Piece::One(c) => to = c,
                _ => *k = back,
            }
        }
        put(from, &mut out);
        if to != from {
            out.push('-');
            put(to, &mut out);
        }
        if pairs {
            let both = |a: char, z: char| (from.max(a) <= to.min(z)).then(|| (from.max(a), to.min(z)));
            for (a, z) in [both('a', 'z'), both('A', 'Z')].into_iter().flatten() {
                _ = write!(out, "{}-{}", (a as u8 ^ 0x20) as char, (z as u8 ^ 0x20) as char);
            }
            if from == to && !from.is_ascii() {
                out.extend(twin(from));
            }
        }
    }
    *k += 1;
    match (out.is_empty(), not) {
        (true, true) => ANY.to_string(),
        (true, false) => r"[^\x00-\x{10ffff}]".to_string(),
        (_, true) => format!("[^{out}]"),
        _ => format!("[{out}]"),
    }
}

/// JSON as JavaScript writes it can hold half a sign, such as the first half of an emoji that was cut in two.
/// Rust has no text with half a sign, so the half becomes the mark for a broken one.
pub fn mend(json: &str) -> std::borrow::Cow<'_, str> {
    if !json.contains("\\ud") && !json.contains("\\uD") {
        return json.into();
    }
    let unit = |at: usize| {
        let four = json.get(at..at + 6).filter(|t| t.starts_with("\\u"))?;
        u16::from_str_radix(&four[2..], 16).ok()
    };
    let mut out = String::with_capacity(json.len());
    let (mut at, mut done) = (0, 0);
    while let Some(next) = json.get(at..).and_then(|rest| rest.find('\\')) {
        at += next;
        let long = match (unit(at), unit(at + 6)) {
            (Some(0xd800..=0xdbff), Some(0xdc00..=0xdfff)) => 12,
            (Some(0xd800..=0xdfff), _) => {
                out.push_str(&json[done..at]);
                out.push_str("\\ufffd");
                done = at + 6;
                6
            }
            (Some(_), _) => 6,
            // the sign after it belongs to it, and it is always a short one
            (None, _) => 2,
        };
        at = (at + long).min(json.len());
    }
    out.push_str(&json[done..]);
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_written_like_in_javascript() {
        assert_eq!(encode_part("a b/ü&(1)'é😀"), "a%20b%2F%C3%BC%26(1)'%C3%A9%F0%9F%98%80");
        assert_eq!(encode_uri("a b/ü&x=1#y%"), "a%20b/%C3%BC&x=1#y%25");
        assert_eq!(decode_part("a%20b%2f%C3%BC+").as_deref(), Some("a b/ü+"));
        assert_eq!([decode_part("100%"), decode_part("%zz"), decode_part("%C3")], [None, None, None]);
        assert_eq!(spaced(" a\u{a0}\n b "), "a b");
        assert_eq!(units("a😀b"), "a\u{e000}\u{e000}b");
    }

    #[test]
    fn numbers_look_like_in_javascript() {
        for (x, s) in [
            (1.0, "1"),
            (-0.0, "0"),
            (0.1 + 0.2, "0.30000000000000004"),
            (1e21, "1e+21"),
            (1.5e-7, "1.5e-7"),
            (123456789012.0, "123456789012"),
            (-2.5, "-2.5"),
            (0.000001, "0.000001"),
        ] {
            assert_eq!(number(x), s);
        }
        assert_eq!(number(f64::NAN), "NaN");
    }

    #[test]
    fn reads_numbers_like_javascript() {
        for (s, x) in [
            ("", 0.0),
            (" 5 ", 5.0),
            ("5.", 5.0),
            ("-.5", -0.5),
            ("1e3", 1000.0),
            ("0x1F", 31.0),
            ("0b101", 5.0),
            ("0o17", 15.0),
            ("-Infinity", f64::NEG_INFINITY),
        ] {
            assert_eq!(to_number(s), x, "{s}");
        }
        for s in ["1_000", "inf", "nan", ".", "e5", "1e", "0x", "0x+5", "-0x10", "5 5"] {
            assert!(to_number(s).is_nan(), "{s}");
        }
    }

    #[test]
    fn patterns_mean_the_same() {
        assert!(!re(r"^\w+$", "").is_match("é") && !re(r"\d", "").is_match("٣") && re(r"^\s$", "").is_match("\u{feff}"));
        assert!(!re(r"^\s$", "").is_match("\u{85}") && !re("^.$", "").is_match("\u{2028}") && re("^[^]$", "").is_match("\n"));
        assert!(re("k[a-c]", "i").is_match("KB") && !re("k", "i").is_match("\u{212a}") && re("k", "iu").is_match("\u{212a}"));
        assert!(re(r"^{(\w+)}$", "").is_match("{name}") && re("^a{2,3}$", "").is_match("aaa") && re("^[[&]$", "").is_match("["));
        assert!(re(r"^[\s-]$", "").is_match("-") && re(r"^[\w-:]+$", "").is_match("a-:") && re(r"^[\s\S]$", "").is_match("\n"));
        assert!(re(r"\bet\b", "").is_match("Caféet et") && fancy(r"(.)\1$", "").is_match("stopp").unwrap_or(false));
        assert!(
            fancy(r"\bet\b(?! al)", "").is_match("Caféet et").unwrap_or(false)
                && !fancy(r"\bet\b(?! al)", "").is_match("bet et al").unwrap_or(true)
        );
        assert!(fancy(r"^(?<a>\w)(?!b)", "i").is_match("Ac").unwrap_or(false) && re("[à]", "i").is_match("À"));
    }

    #[test]
    fn mends_half_signs() {
        let read = |s: &str| serde_json::from_str::<String>(&mend(s)).expect("readable");
        assert_eq!(read(r#""a \ud83d\ude00 b""#), "a 😀 b");
        assert_eq!(read(r#""a \ud83d""#), "a \u{fffd}");
        assert_eq!(read(r#""\ude00\ud83d\ud83d\ude00\n\u00e9""#), "\u{fffd}\u{fffd}😀\né");
        assert_eq!(read(r#""a \\ud83d b""#), "a \\ud83d b");
        assert_eq!(read(r#""\\\ud83dé""#), "\\\u{fffd}é");
        assert_eq!(mend("plain"), "plain");
    }

    #[test]
    fn counts_like_javascript() {
        assert_eq!(len("a😀b"), 4);
        assert_eq!(slice("a😀bc", 3, 5), "bc");
        assert_eq!(slice("héllo", 1, 3), "él");
        assert_eq!(cut("abcdef", 4), "abc…");
        assert_eq!(cut("ab  ef", 5), "ab…");
        assert_eq!(cut("abc", 4), "abc");
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(round(2.5), 3.0);
        assert_eq!(fixed(0.125, 2), "0.13");
        assert_eq!(fixed(1.005, 2), "1.00");
        assert_eq!(fixed(2.5, 0), "3");
        assert_eq!(fixed(-2.5, 0), "-3");
        assert_eq!(fixed(4.66661, 3), "4.667");
        assert_eq!(trim("\u{feff}\u{a0} a \n"), "a");
        assert_eq!(spaced(" a\u{a0}\n b  "), "a b");
        assert_eq!(narrow(" a\u{a0}\n b  "), " a b ");
        assert_eq!(grouped([("b", 1), ("a", 2), ("b", 3)]), [("b", vec![1, 3]), ("a", vec![2])]);
        assert_eq!(tame("a\u{1b}[31m\u{202e}b"), "a [31m b");
    }
}
