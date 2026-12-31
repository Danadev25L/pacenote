//! Words: cutting text into comparable pieces, and knowing which words mean the
//! same thing on a website ("basket" and "cart", "adults" and "passengers").

use crate::js;
use icu_normalizer::DecomposingNormalizerBorrowed;
use regex::Regex;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// Words that say nothing about what a text is about.
const STOP: &str = "a an and are as at be by can do for from get go has have how i if in into is it its just let me my of on or our please so some that the their them then there these they this to up us was we were what when which who will with you your find \
show want need make use using via within without only also any all each one two than";

/// Groups of words that point at the same kind of control. The first word is the name of the group.
const GROUPS: &str = "
login signin sign-in log-in logon
signup register sign-up join enroll create-account
logout signout log-out sign-out
cart basket bag trolley
checkout pay payment purchase buy order
search find lookup explore browse
delete remove trash discard erase clear
settings preferences options configure customize
next continue proceed forward following
previous back prior earlier
submit send apply save confirm ok done update post
filter refine narrow facet
sort order-by arrange ranking
price cost fare rate budget amount $ usd dollar money
people passenger guest adult traveler traveller occupancy party person child children infant senior rider seat ticket
from origin departure depart leaving pickup start
to destination arrival arrive going dropoff return
date calendar day month checkin checkout-date when year week weekend today tomorrow january february march april may june july august september october november december jan feb mar apr jun jul aug sep sept oct nov dec monday tuesday wednesday thursday friday saturday sunday
time hour am pm morning afternoon evening noon night
location city place address zip zipcode postal where near nearby state country region area town store
menu navigation hamburger
more expand all view-all see-all details
close dismiss cancel x
size dimension small medium large xl xxl fit
color colour black white red blue green grey gray pink brown navy
quantity qty count number how-many
review rating star feedback score opinion
add new create plus compose insert
edit change modify rename adjust
reservation booking book reserve table
trip itinerary travel vacation holiday tour cruise
flight airline plane airport nonstop economy cabin
car vehicle rental rent suv truck van sedan
hotel stay room lodging accommodation hostel motel property
restaurant dining food dinner lunch brunch cuisine eat
movie film cinema theater theatre showtime
show series tv episode season watch stream
music song album artist track playlist band concert
game match fixture schedule tournament league
team club roster squad player
score result standings stats statistics table-standings
news article story headline blog
help support faq contact
account profile
language locale translate
phone mobile tel cell telephone
email mail e-mail
women woman ladies female womens
men man male mens
kid boy girl youth toddler baby kids
cheap low lowest sale discount deal clearance offer promo coupon
best top popular trending recommended featured
gift giftcard card voucher
job career hiring position
train rail bus subway metro transit
parking garage park
shipping delivery pickup-option
favorite wishlist like heart saved
share repost
comment reply discussion
download export
upload attach attachment file import
open show unlock reveal
hide collapse less
play start-video listen
home homepage main start-page
category department type genre kind section topic
brand maker manufacturer label
condition used new-condition refurbished
subscribe newsletter follow
status track tracking
policy terms privacy
";

/// Takes off word endings that rarely change what a word is about.
pub fn stem(w: &str) -> String {
    let long = js::len(w);
    let without = |n: usize| &w[..w.len() - n];
    let ends = |list: &[&str]| list.iter().any(|e| w.ends_with(e));
    if long < 4 || w.bytes().any(|b| b.is_ascii_digit()) {
        return w.to_string();
    }
    if ends(&["ies"]) && long > 4 {
        return format!("{}y", without(3));
    }
    if ends(&["iest"]) && long > 5 {
        return format!("{}y", without(4));
    }
    if ends(&["est"]) && long > 5 {
        return without(3).to_string();
    }
    if ends(&["ss", "us", "is"]) {
        return w.to_string();
    }
    if ends(&["ches", "shes", "xes", "zes", "sses"]) {
        return without(2).to_string();
    }
    let w = w.strip_suffix('s').unwrap_or(w);
    let long = js::len(w);
    if let Some(b) = w.strip_suffix("ing").filter(|_| long > 5).or_else(|| w.strip_suffix("ed").filter(|_| long > 4)) {
        return single(b).to_string();
    }
    w.to_string()
}

/// "stopp" becomes "stop", but "fill" and "miss" stay.
fn single(b: &str) -> &str {
    let mut end = b.chars().rev();
    match (end.next(), end.next()) {
        (Some(x), Some(y)) if x == y && x != 'l' && x != 's' && x.len_utf16() == 1 => &b[..b.len() - x.len_utf8()],
        _ => b,
    }
}

static STOPS: LazyLock<HashSet<&str>> = LazyLock::new(|| STOP.split(' ').collect());

static GROUP: LazyLock<HashMap<String, Vec<&str>>> = LazyLock::new(|| {
    let mut all: HashMap<String, Vec<&str>> = HashMap::new();
    for line in GROUPS.trim().lines() {
        let name = line.split(' ').next().unwrap_or_default();
        for w in line.split(' ') {
            all.entry(stem(&w.replace('-', ""))).or_default().push(name);
        }
    }
    all
});

/// Which groups of meaning a word belongs to. A group is named after its first word.
pub fn groups(w: &str) -> &'static [&'static str] {
    GROUP.get(w).map_or(&[], |g| g.as_slice())
}

/// Do two words belong to the same group of meaning?
pub fn related(a: &str, b: &str) -> bool {
    let theirs = groups(b);
    !theirs.is_empty() && groups(a).iter().any(|g| theirs.contains(g))
}

/// All words of the groups that a word belongs to, itself too. Empty if it belongs to none.
pub fn members(w: &str) -> Vec<&'static str> {
    let mine = groups(w);
    let same = GROUP.iter().filter(|(_, theirs)| theirs.iter().any(|g| mine.contains(g)));
    same.map(|(word, _)| word.as_str()).collect()
}

/// Splits text into plain lower-case words. Names stay whole however they are written (GitHub, iPhone, 16GB, e-book),
/// names from program code do not: "addToCart-btn" becomes add, to, cart, btn.
pub fn words(text: &str) -> Vec<String> {
    split(text, false)
}

/// The same for addresses and names from program code, where everything is split: `words(text, true)` in version 1
pub fn code_words(text: &str) -> Vec<String> {
    split(text, true)
}

/// The words that carry meaning, shortened to their stem.
pub fn keys(text: &str) -> Vec<String> {
    meaning(split(text, false))
}

/// The same for addresses and names from program code: `keys(text, true)` in version 1
pub fn code_keys(text: &str) -> Vec<String> {
    meaning(split(text, true))
}

fn meaning(all: Vec<String>) -> Vec<String> {
    all.into_iter().filter(|w| !STOPS.contains(w.as_str())).map(|w| stem(&w)).collect()
}

fn split(text: &str, code: bool) -> Vec<String> {
    static PAIRS: LazyLock<Regex> = LazyLock::new(|| js::re(r"\b(sign|log|check|drop|pick|opt)[\s-]+(in|out|up|off|on)\b", ""));
    static WORD: LazyLock<Regex> = LazyLock::new(|| js::re(r"[\p{L}\p{N}$€£¥]+", "u"));
    let s = camel(&bare(text), code).to_lowercase();
    let s = PAIRS.replace_all(&s, "$1$2");
    let s = joined(&s);
    if s.is_ascii() {
        return s.split(|c: char| !c.is_ascii_alphanumeric() && c != '$').filter(|w| !w.is_empty()).map(str::to_string).collect();
    }
    let mut out = Vec::new();
    for w in WORD.find_iter(&s).map(|m| m.as_str()) {
        // Languages written without spaces are cut into pairs of letters.
        let signs: Vec<char> = w.chars().collect();
        if signs.len() > 1 && signs.iter().any(|c| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}'))
        {
            out.extend(signs.windows(2).map(|two| two.iter().collect::<String>()));
        } else {
            out.push(w.to_string());
        }
    }
    out
}

/// Without accents: "café" becomes "cafe".
fn bare(text: &str) -> Cow<'_, str> {
    static MARKS: LazyLock<Regex> = LazyLock::new(|| js::re(r"\p{M}+", "u"));
    if text.is_ascii() {
        return Cow::Borrowed(text);
    }
    let apart = DecomposingNormalizerBorrowed::new_nfd().normalize(text);
    Cow::Owned(MARKS.replace_all(&apart, "").into_owned())
}

/// "addToCart" becomes "add To Cart". Without `code` only names that begin with two small letters are taken apart.
fn camel(s: &str, code: bool) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    let mut rest = s;
    while !rest.is_empty() {
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
        let (name, after) = rest.split_at(end);
        let small = name.bytes().take_while(u8::is_ascii_lowercase).count();
        if code || (small >= 2 && name.as_bytes().get(small).is_some_and(u8::is_ascii_uppercase)) {
            let mut was = 'A';
            for c in name.chars() {
                if c.is_ascii_uppercase() && !was.is_ascii_uppercase() {
                    out.push(' ');
                }
                out.push(c);
                was = c;
            }
        } else {
            out.push_str(name);
        }
        let end = after.find(|c: char| c.is_ascii_alphanumeric()).unwrap_or(after.len());
        out.push_str(&after[..end]);
        rest = &after[end..];
    }
    out
}

/// "e-book" becomes "ebook", "wi-fi" becomes "wifi", and "men's" becomes "mens".
fn joined(s: &str) -> Cow<'_, str> {
    static LETTER: LazyLock<Regex> = LazyLock::new(|| js::re(r"[\p{L}\p{N}]$", "u"));
    if !s.contains(['-', '\'', '’']) {
        return Cow::Borrowed(s);
    }
    let b = s.as_bytes();
    let small = |at: usize| b.get(at).is_some_and(u8::is_ascii_lowercase);
    let alone = |at: usize| !LETTER.is_match(&s[..at]);
    let glued = |at: usize| {
        small(at + 1) && small(at + 2) && ((at > 0 && small(at - 1) && alone(at - 1)) || (s[..at].ends_with("wi") && alone(at - 2)))
    };
    Cow::Owned(s.char_indices().filter(|(at, c)| !matches!(c, '\'' | '’') && !(*c == '-' && glued(*at))).map(|(_, c)| c).collect())
}

/// How alike two words are, 0 to 1, forgiving one or two typing mistakes.
pub fn close(a: &str, b: &str) -> f64 {
    if a == b {
        return 1.0;
    }
    if a.is_ascii() && b.is_ascii() {
        return near(a.as_bytes(), b.as_bytes());
    }
    let units = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    near(&units(a), &units(b))
}

fn near<T: Copy + PartialEq + Into<u32>>(a: &[T], b: &[T]) -> f64 {
    let (s, l) = if a.len() < b.len() { (a, b) } else { (b, a) };
    let more = l.len() - s.len();
    let digit = |x: &T| (48..58).contains(&(*x).into());
    if s.len() < 3 || s.iter().any(digit) || l.iter().any(digit) {
        return 0.0;
    }
    if l.starts_with(s) {
        return if s.len() >= 4 || more <= 2 { 0.6 + 0.35 * (s.len() as f64 / l.len() as f64) } else { 0.0 };
    }
    if s.len() < 5 || more > 2 {
        return 0.0;
    }
    // How many letters are wrong, missing or too many? One row of the table is enough, `corner` is what stood before on the left.
    let max = if s.len() >= 8 { 2 } else { 1 };
    let mut row: Vec<usize> = (0..=s.len()).collect();
    for (j, x) in l.iter().enumerate() {
        let mut corner = row[0];
        row[0] = j + 1;
        let mut low = j + 1;
        for (i, y) in s.iter().enumerate() {
            let cost = corner + usize::from(x != y);
            corner = row[i + 1];
            row[i + 1] = cost.min(corner + 1).min(row[i] + 1);
            low = low.min(row[i + 1]);
        }
        if low > max {
            return 0.0;
        }
    }
    let wrong = row[s.len()];
    if wrong <= max { 0.85 - 0.15 * (wrong as f64 - 1.0) } else { 0.0 }
}

/// About how many tokens a text costs an AI. The numbers were fitted to what Claude really
/// counted for 33 pages (within about 10%). Used to plan with, never reported as a result.
pub fn tokens(text: &str) -> usize {
    let mut n = 0.0;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let run = |is: fn(&u8) -> bool| rest.bytes().take_while(is).count();
        let size = match c {
            'a'..='z' => run(u8::is_ascii_lowercase),
            'A'..='Z' => {
                let small = rest[1..].bytes().take_while(u8::is_ascii_lowercase).count();
                if small > 0 { small + 1 } else { run(u8::is_ascii_uppercase) }
            }
            '0'..='9' => run(u8::is_ascii_digit),
            _ if js::is_space(c) => rest.find(|c| !js::is_space(c)).unwrap_or(rest.len()),
            _ => c.len_utf8(),
        };
        let (piece, after) = rest.split_at(size);
        rest = after;
        n += match c {
            'a'..='z' | 'A'..='Z' => match size {
                0..=3 => 2.1,
                4..=5 => 1.25,
                6..=8 => 1.7,
                _ => size as f64 * 0.53,
            },
            '0'..='9' => 1.25 * size.div_ceil(3) as f64,
            // Spaces cost nothing, unless there is a new line among them.
            _ if js::is_space(c) && !piece.contains('\n') => continue,
            '\0'..=' ' => 1.8,
            '!'..='~' => 1.05,
            _ => 1.6,
        };
        // JavaScript sees a sign like an emoji as two.
        if c.len_utf16() == 2 {
            n += 1.6;
        }
    }
    n.ceil() as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_like_version_one() {
        assert_eq!(
            words("addToCart-btn GitHub iPhone 16GB e-book Wi-Fi men’s"),
            ["add", "to", "cart", "btn", "github", "iphone", "16gb", "ebook", "wifi", "mens"]
        );
        assert_eq!(code_words("/shop/newArrivals?id=GitHub"), ["shop", "new", "arrivals", "id", "git", "hub"]);
        assert_eq!(words("Sign in, check-out Café 京都駅 £5"), ["signin", "checkout", "cafe", "京都", "都駅", "£5"]);
        assert_eq!(keys("Find the cheapest flights to stopping cities"), ["cheap", "flight", "stop", "city"]);
        assert_eq!(
            (stem("earliest"), stem("boxes"), stem("missed"), stem("glass")),
            ("early".into(), "box".into(), "miss".into(), "glass".into())
        );
        assert!(related("basket", "cart") && related("bus", "train") && !related("cat", "cart"));
    }

    #[test]
    fn forgives_typing_mistakes() {
        assert_eq!(close("lisbon", "lisbon"), 1.0);
        assert_eq!(close("lisbon", "lisbom"), 0.85);
        assert_eq!(close("reservation", "resarvatoin"), 0.0);
        assert_eq!(close("reservation", "reservatian"), 0.85);
        assert_eq!(close("gate", "date"), 0.0);
        assert!((close("comment", "commen") - 0.9).abs() < 1e-9);
    }
}
