//! Reads the arguments of a command, as Node.js does it. The commands of the sister tools read theirs with it too.

use crate::js;
use std::collections::{HashMap, VecDeque};

/// An option that a command understands
pub struct Known {
    pub name: &'static str,
    short: Option<char>,
    /// Does something stand behind it, such as `--start shop.com`?
    text: bool,
    /// Is it on, unless somebody says `--no-..`?
    usual: bool,
}

/// An option with something behind it, such as `--start shop.com`
pub const fn text(name: &'static str, short: Option<char>) -> Known {
    Known { name, short, text: true, usual: false }
}

/// An option that is on or off
pub const fn switch(name: &'static str, short: Option<char>) -> Known {
    Known { name, short, text: false, usual: false }
}

/// An option that is on, unless somebody says `--no-..`
pub const fn usual(name: &'static str) -> Known {
    Known { name, short: None, text: false, usual: true }
}

/// An option as it was written: how, its name, and what stands right behind it
type Written = (String, String, Option<String>);

/// `--start` or `--start=shop.com`
fn long(arg: &str) -> Written {
    match arg[2..].split_once('=').filter(|(name, _)| !name.is_empty()) {
        Some((name, value)) => (format!("--{name}"), name.to_string(), Some(value.to_string())),
        None => (arg.to_string(), arg[2..].to_string(), None),
    }
}

/// `-s` or `-sshop.com`. Of `-yq`, which means `-y -q`, the rest goes back to the arguments.
fn short(arg: &str, args: &mut VecDeque<String>, options: &[Known]) -> Written {
    let mut signs = arg[1..].chars();
    let sign = signs.next().unwrap_or('-');
    let behind = signs.as_str();
    let k = options.iter().find(|k| k.short == Some(sign));
    let text = k.is_some_and(|k| k.text);
    if !text && !behind.is_empty() {
        args.push_front(format!("-{behind}"));
    }
    (format!("-{sign}"), k.map_or(String::new(), |k| k.name.to_string()), Some(behind.to_string()).filter(|b| text && !b.is_empty()))
}

/// What stands behind the name of the command
#[derive(Default)]
pub struct Given {
    switches: HashMap<&'static str, bool>,
    texts: HashMap<&'static str, Vec<String>>,
    /// everything that is no option
    pub rest: Vec<String>,
}

impl Given {
    /// Puts the arguments apart. An error is a sentence for the person who wrote them.
    pub fn read(args: Vec<String>, options: &'static [Known]) -> Result<Given, String> {
        let mut v = Given { switches: options.iter().filter(|k| k.usual).map(|k| (k.name, true)).collect(), ..Given::default() };
        let mut args = VecDeque::from(args);
        while let Some(arg) = args.pop_front() {
            if arg == "--" {
                v.rest.extend(args);
                break;
            }
            if arg.len() < 2 || !arg.starts_with('-') {
                v.rest.push(arg);
                continue;
            }
            let written = if arg.starts_with("--") { long(&arg) } else { short(&arg, &mut args, options) };
            v.take(written, &mut args, options)?;
        }
        Ok(v)
    }

    fn take(&mut self, (written, name, value): Written, args: &mut VecDeque<String>, options: &'static [Known]) -> Result<(), String> {
        let find = |name: &str| options.iter().find(|k| k.name == name);
        let off = || name.strip_prefix("no-").and_then(find).filter(|k| !k.text).map(|k| (k, false));
        let k = find(&name).map(|k| (k, true)).or_else(off);
        let (k, on) = k.ok_or_else(|| format!("Unknown option '{written}'"))?;
        let label = k.short.map_or(String::new(), |c| format!("-{c}, ")) + "--" + k.name;
        if !k.text {
            if value.is_some() {
                return Err(format!("Option '{label}' does not take an argument"));
            }
            self.switches.insert(k.name, on);
            return Ok(());
        }
        let value = match value {
            Some(value) => value,
            None => args.pop_front().ok_or_else(|| format!("Option '{label} <value>' argument missing")).and_then(|next| {
                if next.len() < 2 || !next.starts_with('-') {
                    return Ok(next);
                }
                let other = if written.starts_with("--") { String::new() } else { format!(" or '{written}-XYZ'") };
                Err(format!(
                    "Option '{written}' argument is ambiguous.\nDid you forget to specify the option argument for '{written}'?\nTo specify an option argument starting with a dash use '--{}=-XYZ'{other}.",
                    k.name
                ))
            })?,
        };
        self.texts.entry(k.name).or_default().push(value);
        Ok(())
    }

    /// Is this switch on?
    pub fn on(&self, name: &str) -> bool {
        self.switches.get(name).copied().unwrap_or(false)
    }

    /// Everything that was said for an option that may come several times
    pub fn all(&self, name: &str) -> &[String] {
        self.texts.get(name).map_or(&[], Vec::as_slice)
    }

    /// What was said last for an option. An empty text counts as nothing.
    pub fn text(&self, name: &str) -> Option<&str> {
        self.all(name).last().map(String::as_str).filter(|t| !t.is_empty())
    }

    pub fn number(&self, name: &str) -> Result<Option<f64>, String> {
        let Some(v) = self.all(name).last() else { return Ok(None) };
        match js::trim(v).parse::<f64>() {
            Ok(n) if n.is_finite() && n > 0.0 => Ok(Some(n)),
            _ => Err(format!("--{name} needs a number, not \"{v}\"")),
        }
    }

    /// What was said besides the options, beginning with this word
    pub fn words(&self, from: usize) -> String {
        self.rest.get(from..).unwrap_or_default().join(" ")
    }

    pub fn word(&self, at: usize) -> &str {
        self.rest.get(at).map_or("", String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPTIONS: [Known; 5] =
        [text("model", Some('m')), text("port", None), switch("json", None), switch("quiet", Some('q')), usual("memory")];

    fn read(line: &str) -> Result<Given, String> {
        Given::read(line.split_whitespace().map(String::from).collect(), &OPTIONS)
    }

    #[test]
    fn options_stand_anywhere_and_in_every_form() {
        let v = read("find -ma --model=b shop.com -qmc --no-memory red tea --json -- --port").expect("fine");
        assert_eq!((v.all("model"), v.text("model")), (&["a".to_string(), "b".into(), "c".into()][..], Some("c")));
        assert!(v.on("quiet") && v.on("json") && !v.on("memory") && read("").expect("fine").on("memory"));
        assert_eq!((v.word(1), v.words(2).as_str()), ("shop.com", "red tea --port"));
        assert_eq!(read("--port 80").expect("fine").number("port"), Ok(Some(80.0)));
    }

    #[test]
    fn what_is_wrong_is_said() {
        let no = |line| read(line).err().unwrap_or_default();
        assert_eq!(no("--wrong=1"), "Unknown option '--wrong'");
        assert_eq!(no("-qx"), "Unknown option '-x'");
        assert_eq!(no("--no-model"), "Unknown option '--no-model'");
        assert_eq!(no("-m"), "Option '-m, --model <value>' argument missing");
        assert_eq!(no("--json=1"), "Option '--json' does not take an argument");
        assert!(no("--port --json").starts_with("Option '--port' argument is ambiguous."));
        assert_eq!(read("--port many").expect("fine").number("port"), Err("--port needs a number, not \"many\"".to_string()));
    }
}
