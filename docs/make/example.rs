//! Works out the example in the picture `notes`: what the small model makes of the page in page.json.
//! It has to run again when the model or the notes change. In the folder of the project:
//!
//!   mkdir -p examples && cp docs/make/example.rs examples/
//!   cargo run --example example > docs/make/example.json
//!   rm examples/example.rs

use pacenote::model::MODEL;
use pacenote::notes::notes;
use pacenote::outline::outline;
use pacenote::rank::{Ask, facts};
use pacenote::{Kind, Snap};
use serde_json::json;

const TASK: &str = "What is the cheapest travel book, and what does it cost?";
/// The control whose chance is explained
const NAME: &str = "Travel";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let snap: Snap = serde_json::from_str(&std::fs::read_to_string("docs/make/page.json")?)?;
    let ask = Ask { goal: TASK, ..Ask::default() };
    let short = notes(&snap, &ask);
    let whole = notes(&snap, &Ask { budget: Some(1e6), ..Ask::default() });
    let controls = snap.nodes.iter().filter(|n| n.k == Kind::Control);
    let controls = controls.map(|n| json!({ "name": n.n, "shown": short.shown.contains(&n.i), "chance": short.chance[&n.i] }));
    let rows = facts(&outline(&snap), &ask);
    let row = rows.iter().find(|r| snap.nodes[r.at].k == Kind::Control && snap.nodes[r.at].n == NAME).ok_or("The control is not there")?;
    let all = json!({
        "task": TASK, "name": NAME, "tokens": whole.tokens, "notes": short.tokens, "seen": short.seen, "text": short.text, "left": short.left,
        "controls": controls.collect::<Vec<_>>(), "facts": row.f.to_vec(), "weights": MODEL.w.to_vec(),
    });
    println!("{}", serde_json::to_string_pretty(&all)?);
    Ok(())
}
