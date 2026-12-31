//! The person in front of the terminal: what is said to them, and how they are asked. The sister tools use it too.

use crate::js;
use std::io::{self, IsTerminal, Write};

/// To stdout. Whoever has closed it does not want more.
pub fn print(text: &str) {
    let _ = writeln!(io::stdout(), "{text}");
}

/// To stderr, for everything that only accompanies the answer
pub fn say(text: &str) {
    let _ = writeln!(io::stderr(), "{text}");
}

fn paint(shown: bool, n: u8, text: &str) -> String {
    let plain = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
    if shown && !plain { format!("\x1b[{n}m{text}\x1b[0m") } else { text.to_string() }
}

/// A colour for what goes to stderr. Only a person at a terminal gets one.
pub fn color(n: u8, text: &str) -> String {
    paint(io::stderr().is_terminal(), n, text)
}

/// A colour for what goes to stdout
pub fn ink(n: u8, text: &str) -> String {
    paint(io::stdout().is_terminal(), n, text)
}

pub fn dim(text: &str) -> String {
    color(2, text)
}

/// "1 step", "2 steps"
pub fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// Is a person in front of this?
pub fn person() -> bool {
    io::stdin().is_terminal() && io::stderr().is_terminal()
}

/// Asks the person in front of this. A thread of its own waits for the keyboard, because nobody can stop it from waiting.
pub async fn question(text: String) -> String {
    let _ = write!(io::stderr(), "{text}");
    let (tell, line) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = io::stdin().read_line(&mut line);
        let _ = tell.send(line);
    });
    js::trim(&line.await.unwrap_or_default()).to_string()
}
