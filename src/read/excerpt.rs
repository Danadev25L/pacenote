//! The part of a page for a reader who sees nothing else of it, such as an AI that asks for many pages at once.

use super::*;
use std::ops::Range;

/// A passage has to be at least this good, compared with the best one. On 133 pages with a known answer the text in 500 tokens
/// became a fifth shorter by this, and one answer of 115 was lost.
const LEAST: f64 = 0.5;

/// The part of a page that is about `question`, in about `budget` tokens. A short list stays whole, a gap shows as "…",
/// menus are left out, and the best place comes first. `value` says how well the passage that begins at a place of the
/// snapshot fits, from 0 to about 1, if the caller knows something that the words alone do not tell.
pub fn excerpt(snap: &Snap, question: &str, budget: f64, value: &dyn Fn(usize) -> f64) -> String {
    let o = outline(snap);
    let raw = cut_up(&o, true);
    let leads = leads(&o, &raw);
    let raw: Vec<Block> = raw.into_iter().filter(|b| !(b.nav && leads.contains(&b.at))).collect();
    let mut known = HashSet::new();
    let ask: Vec<String> = keys(question).into_iter().filter(|w| known.insert(w.clone())).collect();
    let mut tables = tables(&o, &raw, &ask);
    let all = units(&o, raw, &mut tables);
    let (mut score, sizes) = scores(&all, &ask, question);
    let best = score.iter().copied().fold(1e-9, f64::max);
    for (s, b) in score.iter_mut().zip(&all) {
        // A sentence at the top of all pages is often news: "We are closed until May".
        let words = *s / best * if b.nav { 2.0 } else { 1.0 };
        let little = b.text.starts_with("image: ") || (b.link && leads.contains(&b.at));
        *s = (words + value(b.at)) * if little { 0.6 } else { 1.0 };
    }
    let tables = if most(question) { ranked(tables, &score) } else { vec![] };
    let facts = facts(&tables, question);
    let whole = whole(&all, &score, &sizes, &facts);
    if tokens(&whole) as f64 <= budget {
        return whole;
    }
    let spent = tokens(&facts) as f64;
    let mut choice = Choice { o: &o, all: &all, score: &score, budget, spent, keep: BTreeMap::new(), heads: HashSet::new() };
    let order = choice.order();
    choice.compared(&order, &tables);
    choice.together(&order);
    choice.tell(&facts, order.first().copied())
}

/// The blocks that consist only of links and buttons. They lead to other pages and say little themselves.
fn leads(o: &Outline, all: &[Block]) -> HashSet<usize> {
    let ends = all.iter().skip(1).map(|b| b.at).chain([o.nodes.len()]);
    let says = |b: &Block, end: usize| o.nodes[b.at..end.max(b.at + 1)].iter().any(|n| n.k == Kind::Text && !js::trim(&n.t).is_empty());
    all.iter().zip(ends).filter(|(b, end)| !b.head && !says(b, *end)).map(|(b, _)| b.at).collect()
}

impl Choice<'_> {
    /// Takes the best passages with what belongs to them, as long as there is room.
    fn together(&mut self, order: &[usize]) {
        let mut misses = 0;
        for i in order {
            let little = self.score[*i] <= LEAST * self.score[order[0]];
            if (little && !self.keep.is_empty()) || self.spent >= self.budget || misses > 30 {
                break;
            }
            if self.keep.contains_key(i) {
                continue;
            }
            let near = self.near(*i);
            let cost: usize = near.clone().filter(|k| !self.keep.contains_key(k)).map(|k| tokens(&self.all[k].text) + 1).sum();
            if near.len() > 1 && cost as f64 <= (self.budget - self.spent).min(self.budget * 0.5) {
                for k in near {
                    self.take(k, &self.all[k].text);
                }
            } else {
                misses += usize::from(!self.take(*i, &self.all[*i].text));
            }
        }
    }

    /// What should not be torn apart: a list with the sentence that leads to it, or the parts of a long paragraph
    fn near(&self, i: usize) -> Range<usize> {
        let (all, me) = (self.all, &self.all[i]);
        let begins = |k: usize| !all[k].head && js::trim_end(&all[k].text).ends_with(':');
        // "You need one of these:" belongs to the list after it.
        let next = all.get(i + 1).filter(|b| begins(i) && b.item != me.item).and_then(|b| b.list);
        let list = next.or(me.list);
        let part = |k: &usize| match list {
            Some(_) => all[*k].list == list && all[*k].section == me.section,
            None => all[*k].at == me.at,
        };
        let from = (0..i).rev().take_while(part).last().unwrap_or(i);
        let to = (i + 1..all.len()).take_while(part).last().unwrap_or(i);
        let leads = list.is_some() && from > 0 && begins(from - 1);
        from - usize::from(leads)..to + 1
    }

    /// The chosen passages, the best place first. What was left out between them shows.
    fn tell(&self, facts: &str, best: Option<usize>) -> String {
        let mut areas: Vec<Vec<usize>> = Vec::new();
        for (i, _) in self.keep.iter().filter(|(_, text)| !text.is_empty()) {
            match areas.last_mut().filter(|a| self.all[a[0]].section == self.all[*i].section) {
                Some(area) => area.push(*i),
                None => areas.push(vec![*i]),
            }
        }
        if let Some(first) = areas.iter().position(|area| best.is_some_and(|b| area.contains(&b))) {
            areas[..=first].rotate_right(1);
        }
        let areas = areas.iter().map(|area| self.area(area));
        let all: Vec<String> = Some(facts.to_string()).filter(|f| !f.is_empty()).into_iter().chain(areas).collect();
        all.join("\n")
    }

    /// The chosen passages under one heading
    fn area(&self, area: &[usize]) -> String {
        let head = self.above(area[0], &self.keep[&area[0]]);
        let mut out: Vec<String> = head.map(|h| format!("# {}", self.o.nodes[h].n)).into_iter().collect();
        for (nth, i) in area.iter().enumerate() {
            if nth > 0 && area[nth - 1] + 1 < *i {
                out.push("…".into());
            }
            out.push(self.keep[i].clone());
        }
        let last = area[area.len() - 1];
        let end = &self.all[last];
        let more = self.all[last + 1..].iter().take_while(|b| (b.list, b.section) == (end.list, end.section) && b.item != end.item).count();
        if end.list.is_some() && more > 0 && !self.keep[&last].contains("\n… +") {
            out.push(format!("… +{more}"));
        }
        out.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A page from lines: "# " is a heading, "- " a row of a list, "> " a link in the menu, "[..]" a picture, the rest are paragraphs.
    fn page(lines: &str) -> Snap {
        let mut nodes = vec![json!({ "k": "box", "p": -1, "r": "navigation" })];
        let mut list = None;
        for line in lines.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let (kind, text) = line.split_once(' ').unwrap_or(("", line));
            if kind != "-" {
                list = None;
            }
            match kind {
                "#" => nodes.push(json!({ "k": "heading", "p": -1, "n": text, "l": 2 })),
                ">" => nodes.push(json!({ "k": "control", "p": 0, "r": "link", "n": text, "u": "/there" })),
                "-" => {
                    let list = *list.get_or_insert_with(|| {
                        nodes.push(json!({ "k": "box", "p": -1, "r": "list" }));
                        nodes.len() - 1
                    });
                    nodes.push(json!({ "k": "box", "p": list, "r": "item" }));
                    nodes.push(json!({ "k": "text", "p": nodes.len() - 1, "t": text }));
                }
                _ => {
                    nodes.push(json!({ "k": "box", "p": -1, "r": "para" }));
                    nodes.push(json!({ "k": "text", "p": nodes.len() - 1, "t": line }));
                }
            }
        }
        serde_json::from_value(json!({ "url": "https://office.example/", "title": "Office", "nodes": nodes })).expect("a page")
    }

    fn filler(about: &str) -> String {
        (0..30)
            .map(|i| {
                format!("# Part {i}\nParagraph {i} is about {about} and is there to make the page long, so that not all of it fits.\n")
            })
            .collect()
    }

    #[test]
    fn a_short_list_stays_whole_with_the_sentence_before_it() {
        let text = format!(
            "{}# Tax your car\nYou need a number from one of these:\n- the letter that reminds you\n- the log book\n- the green slip of a new keeper\n{}",
            filler("gardens"),
            filler("trains")
        );
        let got = excerpt(&page(&text), "Which number do I need to tax my car?", 100.0, &|_| 0.0);
        let whole = "# Tax your car\nYou need a number from one of these:\nthe letter that reminds you\nthe log book\nthe green slip of a new keeper";
        assert!(got.starts_with(whole), "{got}");
    }

    #[test]
    fn what_is_left_out_of_a_long_list_shows() {
        let rows: String =
            (0..200).map(|i| format!("- Room {i} is on floor {}{}\n", i / 10, if i == 77 { " and has a piano" } else { "" })).collect();
        let got = excerpt(&page(&format!("# Rooms\n{rows}")), "Which room has a piano?", 60.0, &|_| 0.0);
        assert!(got.contains("Room 77 is on floor 7 and has a piano"), "{got}");
        assert!(got.lines().any(|l| l == "…") || got.lines().last().is_some_and(|l| l.starts_with("… +")), "{got}");
    }

    #[test]
    fn menus_are_left_out_and_the_best_place_comes_first() {
        let menu: String = (0..20).map(|i| format!("> Opening hours of shop {i}\n")).collect();
        let text = format!("{menu}{}# Opening hours\nWe are open from 9:00 to 17:00.\n{}", filler("shops"), filler("hours"));
        let got = excerpt(&page(&text), "opening hours", 80.0, &|_| 0.0);
        assert!(got.starts_with("# Opening hours\nWe are open from 9:00 to 17:00."), "{got}");
        assert!(!got.contains("of shop"), "{got}");
        assert!(tokens(&got) <= 90, "{}", tokens(&got));
    }

    #[test]
    fn what_stands_at_the_bottom_of_the_page_is_no_part_of_the_last_sentence() {
        let got = excerpt(&page("# Desk\nOpen until five.\n> For our staff\n> Our town"), "desk", 200.0, &|_| 0.0);
        assert_eq!(got, "# Desk\nOpen until five.");
    }

    #[test]
    fn somebody_who_knows_more_than_the_words_is_heard() {
        let snap = page(&format!("{}# Closing\nThe doors are locked at ten.\n{}", filler("gardens"), filler("trains")));
        let at = snap.nodes.iter().position(|n| n.t.starts_with("The doors")).expect("the sentence");
        let got = excerpt(&snap, "until when may guests stay", 60.0, &|i| if i == at { 1.0 } else { 0.0 });
        assert!(got.starts_with("# Closing\nThe doors are locked at ten."), "{got}");
    }

    #[test]
    fn a_small_page_is_shown_as_it_is() {
        let got = excerpt(&page("# Desk\nOpen until five.\nCall first."), "anything", 200.0, &|_| 0.0);
        assert_eq!(got, "# Desk\nOpen until five. Call first.");
        assert_eq!(excerpt(&page(""), "anything", 200.0, &|_| 0.0), "");
    }
}
