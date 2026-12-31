//! From a text the AI quoted to the thing on the page it means.
//! Works on the page as it was read, so it finds exactly what the AI saw.

use crate::js;
use crate::types::{Kind, Node};
use crate::words::keys;
use std::collections::{HashMap, HashSet};

/// What was found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit<'a> {
    pub i: u32,
    pub n: &'a Node,
    /// how many others fit just as well
    pub twins: u32,
}

/// Small letters, without quotes, the mark for a picture and the dots of a text that was cut
fn plain(s: &str) -> String {
    let small = s.to_lowercase();
    let mut s = small.strip_prefix("image: ").unwrap_or(&small).to_string();
    s.retain(|c| !"“”\"'‘’`".contains(c));
    js::spaced(s.strip_suffix('…').unwrap_or(&s))
}

/// Finds the thing with this text. `nodes` are the nodes of a page, or some of them: `seek(&snap.nodes, ...)`.
/// `chance` comes from the notes and decides between twins, `role` is the kind of thing that is wanted.
pub fn seek<'a>(nodes: impl IntoIterator<Item = &'a Node>, text: &str, chance: Option<&HashMap<u32, f64>>, role: &str) -> Option<Hit<'a>> {
    let want = Want::new(text)?;
    // the node, its points and its chance
    let mut best: Option<(&Node, f64, f64)> = None;
    let mut twins = 0;
    for n in nodes.into_iter().filter(|n| n.i > 0 && n.k != Kind::Box) {
        let mut s = want.points(n, text);
        if s < 25.0 {
            continue;
        }
        s += if n.k == Kind::Control { 6.0 } else { 0.0 };
        s += if !role.is_empty() && n.r == role { 8.0 } else { 0.0 };
        s -= if n.off || n.is("disabled") { 12.0 } else { 0.0 };
        let c = chance.and_then(|c| c.get(&n.i)).copied().unwrap_or(0.0);
        let Some((_, top, luck)) = best else {
            best = Some((n, s, c));
            continue;
        };
        if (top - s).abs() < 0.5 {
            twins += 1;
        } else if s > top {
            twins = 0;
        }
        if s > top + 0.5 || ((top - s).abs() <= 0.5 && c > luck) {
            best = Some((n, s, c));
        }
    }
    best.map(|(n, ..)| Hit { i: n.i, n, twins })
}

struct Want {
    text: String,
    size: f64,
    keys: Vec<String>,
}

impl Want {
    fn new(text: &str) -> Option<Self> {
        let text = plain(text);
        (!text.is_empty()).then(|| Want { size: js::len(&text) as f64, keys: keys(&text), text })
    }

    /// 0 to 100: how well does what stands on the page fit?
    fn points(&self, n: &Node, text: &str) -> f64 {
        let option = if n.o.iter().any(|o| o == text) { text } else { "" };
        // What stands in a field is a weaker sign than what something is called.
        let all = [(n.said(), 1.0), (&n.v, 0.6), (&n.ph, 1.0), (&n.guess, 1.0), (option, 1.0)];
        all.iter().filter(|(have, _)| !have.is_empty()).map(|(have, weight)| self.fits(&plain(have)) * weight).fold(0.0, f64::max)
    }

    fn fits(&self, have: &str) -> f64 {
        let size = js::len(have) as f64;
        if have.is_empty() {
            0.0
        } else if have == self.text {
            100.0
        } else if have.starts_with(&self.text) {
            80.0 - ((size - self.size) / 10.0).min(20.0)
        } else if self.text.starts_with(have) && size > 3.0 {
            70.0 - ((self.size - size) / 4.0).min(30.0)
        } else if self.size > 2.0 && have.contains(&self.text) {
            60.0 - ((size - self.size) / 20.0).min(20.0)
        } else if self.keys.len() > 1 {
            let words: HashSet<String> = keys(have).into_iter().collect();
            let part = self.keys.iter().filter(|w| words.contains(*w)).count() as f64 / self.keys.len() as f64;
            if part > 0.7 { 45.0 * part - (words.len() as f64 / 5.0).min(15.0) } else { 0.0 }
        } else {
            0.0
        }
    }
}
