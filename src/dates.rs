//! Dates in the many ways people and websites write them.

use crate::js;
use regex::Regex;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
const DAY: i64 = 86_400;

/// Turns "June 14, 2027", "14.6.2027" or "3 pm" into what date and time fields want.
/// Nothing if the text is no date.
pub fn date_value(role: &str, text: &str) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    value_on(local_day(now), role, text)
}

/// The same for any day that is taken as today.
fn value_on(today: i64, role: &str, text: &str) -> String {
    static CLOCK: LazyLock<Regex> = LazyLock::new(|| js::re(r"(\d{1,2})(?::(\d{2}))?\s*(am|pm)?\s*$", "i"));
    static HOUR: LazyLock<Regex> = LazyLock::new(|| js::re(r"^\d{2}:\d{2}", ""));
    static HALF: LazyLock<Regex> = LazyLock::new(|| js::re(r":|am|pm", "i"));
    static BEHIND_T: LazyLock<Regex> = LazyLock::new(|| js::re(r"T(\d{2}:\d{2})", ""));
    let t = js::trim(text);
    let time = || {
        let Some(m) = CLOCK.captures(t) else { return String::new() };
        let half = m.get(3).map(|h| h.as_str().to_lowercase());
        let hour = m[1].parse().unwrap_or(0) % if half.is_some() { 12 } else { 24 } + if half.as_deref() == Some("pm") { 12 } else { 0 };
        format!("{hour:02}:{}", m.get(2).map_or("00", |x| x.as_str()))
    };
    if role == "time" {
        return if HOUR.is_match(t) { t[..5].to_string() } else { time() };
    }
    let Some([year, month, day]) = parts(t, today) else { return String::new() };
    match role {
        "month" => format!("{year}-{month:0>2}"),
        "datetime" => {
            let behind = BEHIND_T.captures(t).map(|m| m[1].to_string());
            let clock = behind.or_else(|| Some(time()).filter(|c| HALF.is_match(t) && !c.is_empty()));
            format!("{year}-{month:0>2}-{day:0>2}T{}", clock.unwrap_or_else(|| "12:00".to_string()))
        }
        _ => format!("{year}-{month:0>2}-{day:0>2}"),
    }
}

/// Year, month and day
fn parts(t: &str, today: i64) -> Option<[String; 3]> {
    static ISO: LazyLock<Regex> = LazyLock::new(|| js::re(r"^(\d{4})-(\d{1,2})(?:-(\d{1,2}))?", ""));
    static DOTS: LazyLock<Regex> = LazyLock::new(|| js::re(r"^(\d{1,2})\.(\d{1,2})\.(\d{2,4})", ""));
    static YEAR: LazyLock<Regex> = LazyLock::new(|| js::re(r"\d{4}", ""));
    if let Some(m) = ISO.captures(t) {
        return Some([m[1].to_string(), m[2].to_string(), m.get(3).map_or("1", |d| d.as_str()).to_string()]);
    }
    if let Some(m) = DOTS.captures(t) {
        let year = if m[3].len() == 2 { format!("20{}", &m[3]) } else { m[3].to_string() };
        return Some([year, m[2].to_string(), m[1].to_string()]);
    }
    let (mut year, mut month, mut day) = if YEAR.is_match(t) {
        civil(moment(t)?.local())
    } else {
        // Without a year the next such day is meant.
        let at = moment(&format!("{t} {}", civil(today).0))?.local();
        let (y, m, d) = civil(at);
        if at < today { (y + 1, m, d) } else { (y, m, d) }
    };
    (year, month, day) = civil(days(year, month, day));
    Some([year.to_string(), month.to_string(), day.to_string()])
}

/// The day a text names, as 2027-06-14, or nothing if it is not a date.
pub fn day(text: &str) -> String {
    static LIKE: LazyLock<Regex> = LazyLock::new(|| {
        let month = format!("({})[a-z]*", MONTHS.join("|"));
        js::re(
            &format!(
                r"\b{month}\.?\s+\d|\d(st|nd|rd|th)?\.?\s+(of\s+)?{month}|\b\d{{1,2}}[./-]\d{{1,2}}[./-]\d{{2,4}}\b|\b\d{{4}}-\d{{2}}-\d{{2}}\b"
            ),
            "i",
        )
    });
    static TH: LazyLock<Regex> = LazyLock::new(|| js::re(r"(\d)(st|nd|rd|th)\b", "i"));
    static OF: LazyLock<Regex> = LazyLock::new(|| js::re(r"\bof\b", "i"));
    if LIKE.is_match(text) { date_value("date", &OF.replace(&TH.replace(text, "$1"), "")) } else { String::new() }
}

/// The name of a form, and what makes it from a text
pub type Form = (&'static str, fn(&str) -> String);

/// The same day in the forms that fields ask for.
pub const DATE_FORMS: [Form; 5] = [
    ("iso", day),
    ("us", |v| form(v, |y, m, d| format!("{m}/{d}/{y}"))),
    ("uk", |v| form(v, |y, m, d| format!("{d}/{m}/{y}"))),
    ("eu", |v| form(v, |y, m, d| format!("{d}.{m}.{y}"))),
    ("short", |v| form(v, |y, m, d| format!("{}/{}/{y}", m.trim_start_matches('0'), d.trim_start_matches('0')))),
];

fn form(text: &str, write: fn(&str, &str, &str) -> String) -> String {
    let day = day(text);
    let mut p = day.split('-');
    match (p.next(), p.next(), p.next()) {
        (Some(y), Some(m), Some(d)) => write(y, m, d),
        _ => String::new(),
    }
}

/// Milliseconds since 1970 for a date in plain English, in Greenwich. What is no date is not a number.
pub(crate) fn milliseconds(text: &str) -> f64 {
    moment(&format!("{text} UTC")).map_or(f64::NAN, |m| (m.day * DAY + m.second) as f64 * 1000.0)
}

/// A point in time as a text names it. `zone` are the seconds east of Greenwich, if the text says so.
struct Moment {
    day: i64,
    second: i64,
    zone: Option<i64>,
}

impl Moment {
    /// The day on the calendar here
    fn local(&self) -> i64 {
        let at = self.day * DAY + self.second;
        self.zone.map_or(at.div_euclid(DAY), |zone| local_day(at - zone))
    }
}

/// The day on the calendar here, for seconds since 1970
fn local_day(seconds: i64) -> i64 {
    // SAFETY: `tm` holds only numbers (and a pointer nobody reads), and both pointers are good for the whole call.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        #[cfg(unix)]
        libc::localtime_r(&seconds, &mut tm);
        #[cfg(windows)]
        libc::localtime_s(&mut tm, &seconds);
        tm
    };
    days(i64::from(tm.tm_year) + 1900, i64::from(tm.tm_mon) + 1, i64::from(tm.tm_mday))
}

/// Days since 1970. A day that is too large runs over into the next month.
fn days(year: i64, month: i64, day: i64) -> i64 {
    // The year begins in March here, so that the leap day is its last.
    let y = if month > 2 { year } else { year - 1 };
    let from_march = (month + 9) % 12;
    y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * from_march + 2) / 5 + day - 1 - 719_468
}

pub(crate) fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let from_march = (5 * of_year + 2) / 153;
    let month = if from_march < 10 { from_march + 3 } else { from_march - 9 };
    (year + era * 400 + i64::from(month <= 2), month, of_year - (153 * from_march + 2) / 5 + 1)
}

#[derive(Clone, Copy, PartialEq)]
enum Token {
    /// the number, and how many digits it had
    Number(i64, usize),
    Month(i64),
    /// am or pm, and the hours to add
    Half(i64),
    /// seconds east of Greenwich
    Zone(i64),
    Word,
    Space,
    Sign(char),
    Other,
}

/// What `new Date(text)` reads: almost anything with a day and a month in it. This follows the reader of V8, because
/// the AI and the websites were tried with that one: words before the first number are ignored, any later one spoils it.
fn moment(text: &str) -> Option<Moment> {
    let t = tokens(text);
    let sign = |at: usize, c: char| t.get(at) == Some(&Token::Sign(c));
    let (mut day, mut clock) = (Vec::new(), Vec::new());
    let (mut month, mut half) = (None, None);
    // sign, hours and minutes of the time zone
    let mut zone: (i64, Option<i64>, Option<i64>) = (0, None, None);
    let mut number = false;
    let mut k = 0;
    while let Some(token) = t.get(k) {
        k += 1;
        let next = t.get(k).copied();
        let minute = |n: i64, clock: &[i64]| (1..=2).contains(&clock.len()) && n < 60 || clock.len() == 3 && n < 1000;
        match *token {
            Token::Number(n, _) => {
                number = true;
                if sign(k, ':') {
                    k += 1;
                    if clock.len() == 4 || (sign(k, ':') && !clock.is_empty()) {
                        return None;
                    }
                    clock.push(n);
                    if sign(k, ':') {
                        clock.push(0);
                        k += 1;
                    } else if sign(k, '.') {
                        k += 1;
                    }
                    continue;
                }
                let dot = sign(k, '.');
                k += usize::from(dot);
                if dot && minute(n, &clock) {
                    let Some(Token::Number(part, _)) = t.get(k).copied() else { return None };
                    k += 1;
                    clock.extend([n, part]);
                    clock.resize(4, 0);
                } else if zone.1.is_some() && zone.2.is_none() && n < 60 {
                    zone.2 = Some(n);
                } else if minute(n, &clock) {
                    clock.push(n);
                    clock.resize(4, 0);
                    if !matches!(t.get(k), None | Some(Token::Space | Token::Zone(0) | Token::Sign('+' | '-'))) {
                        return None;
                    }
                } else {
                    if day.len() == 3 {
                        return None;
                    }
                    day.push(n);
                    k += usize::from(sign(k, '-'));
                }
            }
            Token::Half(hours) if !clock.is_empty() => half = Some(hours),
            Token::Month(n) => {
                month = Some(n);
                k += usize::from(sign(k, '-'));
            }
            Token::Zone(z) if number => zone = (z.signum(), Some(z.abs() / 3600), Some(0)),
            Token::Word | Token::Half(_) | Token::Zone(_) => {
                if number || matches!(next, Some(Token::Number(..))) {
                    return None;
                }
            }
            Token::Sign(c @ ('+' | '-')) if (zone.1, zone.2) == (Some(0), Some(0)) || !clock.is_empty() => {
                let (n, digits) = if let Some(Token::Number(n, digits)) = next { (n, digits) } else { (0, 0) };
                k += usize::from(digits > 0);
                number = true;
                zone = match digits {
                    _ if sign(k, ':') => (0, Some(n), None),
                    1 | 2 => (0, Some(n), Some(0)),
                    3 | 4 => (0, Some(n / 100), Some(n % 100)),
                    _ => return None,
                };
                zone.0 = if c == '-' { -1 } else { 1 };
            }
            Token::Sign('+' | '-' | ')') if number => return None,
            _ => {}
        }
    }
    let first = *day.first()?;
    day.resize(3, 1);
    let is_day = |n: i64| (1..=31).contains(&n);
    let (year, month, day) = match month {
        None if is_day(first) => (day[2], day[0], day[1]),
        None => (day[0], day[1], day[2]),
        Some(m) if is_day(first) => (day[1], m, day[0]),
        Some(m) => (day[0], m, day[1]),
    };
    let year = year
        + if year < 50 {
            2000
        } else if year < 100 {
            1900
        } else {
            0
        };
    clock.resize(4, 0);
    if let Some(hours) = half {
        if clock[0] > 12 {
            return None;
        }
        clock[0] = clock[0] % 12 + hours;
    }
    let good = clock[0] < 24 && clock[1] < 60 && clock[2] < 60 && clock[3] < 1000 || clock[..] == [24, 0, 0, 0];
    if !good || !(1..=12).contains(&month) || !is_day(day) || year > 275_759 {
        return None;
    }
    let second = clock[0] * 3600 + clock[1] * 60 + clock[2];
    let zone = zone.1.map(|hours| (if zone.0 < 0 { -1 } else { 1 }) * (hours * 3600 + zone.2.unwrap_or(0) * 60));
    Some(Moment { day: days(year, month, day), second, zone })
}

fn tokens(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let word = |c: char| c >= 'A' && !js::is_space(c);
        let end = |is: &dyn Fn(char) -> bool| rest.find(|c| !is(c)).unwrap_or(rest.len());
        let (size, token) = match c {
            '0'..='9' => {
                let size = end(&|c| c.is_ascii_digit());
                let digits = rest[..size].trim_start_matches('0');
                (size, Token::Number(digits[..digits.len().min(9)].parse().unwrap_or(0), size))
            }
            ':' | '-' | '+' | '.' | ')' => (1, Token::Sign(c)),
            '(' => (brackets(rest), Token::Other),
            _ if word(c) => {
                let size = end(&word);
                (size, keyword(&rest[..size]))
            }
            _ => (c.len_utf8(), if js::is_space(c) { Token::Space } else { Token::Other }),
        };
        out.push(token);
        rest = &rest[size..];
    }
    out
}

/// How long is the text in brackets at the beginning?
fn brackets(s: &str) -> usize {
    let mut open = 0;
    for (at, c) in s.char_indices() {
        open += i32::from(c == '(') - i32::from(c == ')');
        if open == 0 {
            return at + 1;
        }
    }
    s.len()
}

fn keyword(word: &str) -> Token {
    let w = word.to_ascii_lowercase();
    if let Some(n) = MONTHS.iter().position(|m| w.starts_with(m)) {
        return Token::Month(n as i64 + 1);
    }
    let zone = |hours: i64| Token::Zone(hours * 3600);
    match w.as_str() {
        "am" => Token::Half(0),
        "pm" => Token::Half(12),
        "ut" | "utc" | "gmt" | "z" => zone(0),
        "edt" => zone(-4),
        "est" | "cdt" => zone(-5),
        "cst" | "mdt" => zone(-6),
        "mst" | "pdt" => zone(-7),
        "pst" => zone(-8),
        _ => Token::Word,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_dates_in_many_forms() {
        for t in ["June 14, 2027", "14 June 2027", "14.6.2027", "2027-06-14", "6/14/2027", "14th of June 2027", "Mon Jun 14 2027"] {
            assert_eq!(day(t), "2027-06-14", "{t}");
        }
        assert_eq!(day("Monday, June 14th 2027"), "2027-06-14");
        assert_eq!((date_value("date", "June 14, 2027"), date_value("date", "14.6.2027")), ("2027-06-14".into(), "2027-06-14".into()));
        assert_eq!((date_value("time", "3 pm"), date_value("time", "3:30 pm")), ("15:00".into(), "15:30".into()));
        assert_eq!(date_value("datetime", "2027-06-14 3:30 pm"), "2027-06-14T15:30");
        assert_eq!(date_value("datetime", "June 14, 2027 3 pm"), "");
        assert_eq!(date_value("datetime", "June 14, 2027 3:00 pm"), "2027-06-14T15:00");
        assert_eq!((date_value("month", "June 2027"), date_value("month", "2027-06-14")), ("2027-06".into(), "2027-06".into()));
        assert_eq!(day("green tea 14"), "");
        assert_eq!((day("hello"), day("June 14, 2027 and more")), (String::new(), String::new()));
        assert_eq!(DATE_FORMS.map(|(_, f)| f("June 4, 2027")), ["2027-06-04", "06/04/2027", "04/06/2027", "04.06.2027", "6/4/2027"]);
    }

    #[test]
    fn without_a_year_the_next_such_day_is_meant() {
        let on = |y, m, d, text| value_on(days(y, m, d), "date", text);
        assert_eq!(on(2026, 12, 30, "June 14"), "2027-06-14");
        assert_eq!(on(2026, 6, 14, "June 14"), "2026-06-14");
        assert_eq!(on(2026, 6, 15, "14 June"), "2027-06-14");
        // The next year has no such day.
        assert_eq!(on(2028, 3, 1, "Feb 29"), "2029-03-01");
    }

    #[test]
    fn the_calendar_is_right() {
        for d in [-800_000, -719_468, -1, 0, 59, 11_016, 20_818, 2_000_000] {
            let (y, m, day) = civil(d);
            assert_eq!(days(y, m, day), d);
        }
        assert_eq!(civil(days(2027, 2, 30)), (2027, 3, 2));
        assert_eq!(milliseconds("June 14, 2027"), 1_812_931_200_000.0);
    }
}
