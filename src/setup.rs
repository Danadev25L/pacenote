//! Connects a tool with the AI programs on this computer, so that nobody has to look for their settings.
//!
//! A program that has a command for this gets called. The others keep a JSON file, and one entry goes in there:
//! the rest of that file stays as it is, to the last space.

use crate::engine::{Say, find_lightpanda, has_lightpanda, install_lightpanda};
use crate::{Error, Result, js};
use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use regex::Regex;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, io};
use tokio::process::Command;

/// Asks the person something and gives back what they typed.
pub type Ask = Arc<dyn Fn(String) -> BoxFuture<'static, String> + Send + Sync>;

/// What to connect and how. Without `ask` and without `yes` it only tells what it would do.
#[derive(Clone, Default)]
pub struct Connect {
    /// Of the entry, and of the package on npm
    pub name: String,
    /// The name for people. Empty: the same
    pub title: String,
    /// The program that is to be started. Not set: the one that is running now
    pub bin: Option<PathBuf>,
    /// What makes it an MCP server. Empty: `mcp`
    pub args: Vec<String>,
    /// A sentence to try
    pub example: String,
    /// Some of the programs, by their short names. Empty: all that are found
    pub only: Vec<String>,
    /// Takes it out again
    pub remove: bool,
    /// Only shows what to do by hand
    pub print: bool,
    /// Does not ask
    pub yes: bool,
    /// The programs start it with npx in any case
    pub npx: bool,
    /// Downloads Lightpanda as well if it is missing, so that the first question does not have to wait for it
    pub browser: bool,
    /// Where the lines go. Not set: to stderr
    pub say: Option<Say>,
    pub ask: Option<Ask>,
    /// The next three are for tests, which hand in another computer. `darwin`, `linux` or `win32`, empty: this one
    pub platform: String,
    pub home: Option<PathBuf>,
    pub env: Option<IndexMap<String, String>>,
}

/// What became of one program
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Planned,
    Connected,
    Already,
    Removed,
    Not,
    ByHand,
    Failed,
}

impl State {
    /// The word for it, as a person reads it
    pub fn as_str(self) -> &'static str {
        match self {
            State::Connected => "connected",
            State::Already => "already connected",
            State::Removed => "removed",
            State::Not => "not connected",
            State::ByHand => "by hand",
            State::Failed => "failed",
            State::Planned => "planned",
        }
    }
}

impl Serialize for State {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

/// One program and what became of it
#[derive(Clone, Debug, Serialize)]
pub struct Program {
    pub id: &'static str,
    pub title: &'static str,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// The old settings file, if there was one
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy: Option<PathBuf>,
}

/// The programs that were found
#[derive(Clone, Debug, Serialize)]
pub struct Connected {
    pub ok: bool,
    pub programs: Vec<Program>,
}

/// Connects a tool with the AI programs on this computer, or takes it out again.
/// The only error is a name that is none of the programs. What goes wrong with one program is in its row.
pub async fn connect(o: Connect) -> Result<Connected> {
    let c = Here::new(o);
    let table = c.table();
    if let Some(odd) = c.o.only.iter().find(|id| !table.iter().any(|row| row.id == id.as_str())) {
        let ids: Vec<_> = table.iter().map(|row| row.id).collect();
        return Err(Error::new(format!("\"{odd}\" is not one of the programs. They are: {}", ids.join(", "))));
    }
    let chosen = table.into_iter().filter(|row| c.o.only.is_empty() || c.o.only.iter().any(|id| id == row.id));
    let chosen: Vec<Row> = chosen.map(|row| Row { file: row.bin.and_then(|bin| c.which(bin)), ..row }).collect();
    if c.o.print {
        for row in &chosen {
            c.say(&format!("{}\n{}\n", row.title, c.instructions(row).await?));
        }
        return Ok(Connected { ok: true, programs: Vec::new() });
    }
    let (here, missing): (Vec<Row>, Vec<Row>) = chosen.into_iter().partition(Row::is_here);
    let mut found = Vec::new();
    for row in here {
        found.push(c.plan(row).await);
    }
    let missing: Vec<Row> = missing.into_iter().filter(|row| row.id != "t3").collect();
    let width = found.iter().map(|p| p.row.title.len()).max().unwrap_or(0);
    c.tell_plans(&found, &missing, width);
    let planned = found.iter().any(|p| p.state == State::Planned);
    if planned && !c.o.yes && !c.may().await {
        return Ok(result(found, true));
    }
    let mut fresh = Vec::new();
    for p in found.iter_mut().filter(|p| p.state == State::Planned) {
        c.carry_out(p, width).await;
        if p.state != State::Failed {
            fresh.push(p.row.title);
        }
    }
    c.tell_end(&found, &missing, &fresh);
    if c.o.browser && found.iter().any(|p| matches!(p.state, State::Connected | State::Already)) {
        c.fetch().await;
    }
    let ok = !found.is_empty() && found.iter().all(|p| p.state != State::Failed);
    Ok(result(found, ok))
}

fn result(found: Vec<Plan>, ok: bool) -> Connected {
    let programs =
        found.into_iter().map(|p| Program { id: p.row.id, title: p.row.title, state: p.state, why: p.why, copy: p.copy }).collect();
    Connected { ok, programs }
}

/// How a program starts the tool
struct Start {
    command: String,
    args: Vec<String>,
}

impl Start {
    fn words(&self) -> Vec<String> {
        std::iter::once(&self.command).chain(&self.args).cloned().collect()
    }

    fn json(&self) -> Value {
        json!({ "command": self.command, "args": self.args })
    }
}

/// Where the entry stands: in which file, and under which names
#[derive(Clone)]
struct Spot {
    file: PathBuf,
    path: Vec<String>,
}

/// One AI program
#[derive(Default)]
struct Row {
    id: &'static str,
    title: &'static str,
    /// Its own command
    bin: Option<&'static str>,
    /// Where that command is on this computer
    file: Option<PathBuf>,
    /// The program is installed if one of these is there.
    signs: Vec<PathBuf>,
    /// Where its files have the entry. A new one goes to the first.
    spots: Vec<Spot>,
    toml: Option<PathBuf>,
}

impl Row {
    fn is_here(&self) -> bool {
        self.file.is_some() || self.signs.iter().any(|f| f.exists())
    }

    /// Has it a command that adds an entry, or one that takes it out?
    fn has_command(&self, remove: bool) -> bool {
        matches!(self.id, "claude" | "codex" | "gemini") || (self.id == "opencode" && !remove)
    }

    /// What the entry looks like in its file
    fn shape(&self, s: &Start) -> Value {
        match self.id {
            "opencode" => json!({ "type": "local", "command": s.words() }),
            "cursor" => json!({ "type": "stdio", "command": s.command, "args": s.args }),
            "vscode" => json!({ "type": "stdio", "command": s.command, "args": s.args, "tools": ["*"] }),
            _ => s.json(),
        }
    }
}

/// What has to happen for one program: `how` is for the person, the rest does it.
#[derive(Default)]
struct Plan {
    row: Row,
    state: State,
    why: Option<String>,
    copy: Option<PathBuf>,
    how: String,
    spot: Option<Spot>,
    /// Its own command has to be called with these words, one list after the other.
    calls: Vec<Vec<String>>,
    /// If it has no command: what goes into its file. Nothing means that the entry is taken out.
    entry: Option<Value>,
}

/// This computer, and what is wanted from it
struct Here {
    o: Connect,
    title: String,
    start: Start,
    windows: bool,
    env: IndexMap<String, String>,
    home: PathBuf,
    config: PathBuf,
    data: PathBuf,
}

/// Codex stops a tool after a minute. A whole task can take longer.
const PATIENCE: &str = "tool_timeout_sec = 600";

impl Here {
    fn new(mut o: Connect) -> Here {
        let platform = std::mem::take(&mut o.platform);
        let windows = if platform.is_empty() { cfg!(windows) } else { platform == "win32" };
        let mac = if platform.is_empty() { cfg!(target_os = "macos") } else { platform == "darwin" };
        let env = o.env.take().unwrap_or_else(|| {
            let text = |v: std::ffi::OsString| v.to_string_lossy().into_owned();
            std::env::vars_os().map(|(k, v)| (text(k), text(v))).collect()
        });
        let home = o.home.take().or_else(std::env::home_dir).unwrap_or_default();
        let title = if o.title.is_empty() { o.name.clone() } else { o.title.clone() };
        let start = starter(&o, windows);
        let mut c = Here { o, title, start, windows, env, config: home.join(".config"), data: PathBuf::new(), home };
        if let Some(folder) = c.var("XDG_CONFIG_HOME") {
            c.config = folder;
        }
        c.data = match (windows, mac) {
            (true, _) => c.var("APPDATA").unwrap_or_else(|| c.home.join("AppData").join("Roaming")),
            (_, true) => c.home.join("Library").join("Application Support"),
            _ => c.config.clone(),
        };
        c
    }

    fn say(&self, text: &str) {
        match &self.o.say {
            Some(say) => say(text),
            None => drop(writeln!(io::stderr(), "{text}")),
        }
    }

    /// A folder from the environment. Windows does not care about capital letters there.
    fn var(&self, name: &str) -> Option<PathBuf> {
        let same = |k: &str| if self.windows { k.eq_ignore_ascii_case(name) } else { k == name };
        self.env.iter().find(|(k, v)| same(k) && !v.is_empty()).map(|(_, v)| PathBuf::from(v))
    }

    /// One row per program, as its official docs had it in December 2026.
    fn table(&self) -> Vec<Row> {
        let name = &self.o.name;
        let (home, data, config) = (&self.home, &self.data, &self.config);
        let servers = |file: PathBuf| Spot { file, path: vec!["mcpServers".into(), name.clone()] };
        let from = |var: &str, usual: PathBuf| self.var(var).unwrap_or(usual);
        let codex = from("CODEX_HOME", home.join(".codex"));
        // Windsurf has been called Devin Desktop since June 2026, with a new file. An old Windsurf only knows the old one.
        let devin = if self.windows { data } else { config }.join("devin");
        let renamed = devin.exists() || data.join("Devin").exists();
        let windsurf = home.join(".codeium").join("windsurf");
        // Version 1 of opencode and version 2 have different places for the entry. Version 2 still reads the old one.
        let opencode = ["opencode.jsonc", "opencode.json"].into_iter().flat_map(|f| {
            let file = config.join("opencode").join(f);
            let old = Spot { file: file.clone(), path: vec!["mcp".into(), name.clone()] };
            [old, Spot { file, path: vec!["mcp".into(), "servers".into(), name.clone()] }]
        });
        vec![
            Row {
                id: "claude",
                title: "Claude Code",
                bin: Some("claude"),
                signs: vec![home.join(".claude")],
                spots: vec![servers(from("CLAUDE_CONFIG_DIR", home.clone()).join(".claude.json"))],
                ..Row::default()
            },
            Row {
                id: "codex",
                title: "Codex",
                bin: Some("codex"),
                toml: Some(codex.join("config.toml")),
                signs: vec![codex],
                ..Row::default()
            },
            Row {
                id: "gemini",
                title: "Gemini CLI",
                bin: Some("gemini"),
                spots: vec![servers(from("GEMINI_CLI_HOME", home.clone()).join(".gemini").join("settings.json"))],
                ..Row::default()
            },
            Row { id: "opencode", title: "opencode", bin: Some("opencode"), spots: opencode.collect(), ..Row::default() },
            Row {
                id: "cursor",
                title: "Cursor",
                signs: vec![data.join("Cursor"), home.join(".cursor")],
                spots: vec![servers(home.join(".cursor").join("mcp.json"))],
                ..Row::default()
            },
            // Not `code --add-mcp`: that is for the old kind of chat, which ends in February 2027. Copilot reads this file.
            Row {
                id: "vscode",
                title: "VS Code",
                signs: vec![data.join("Code"), data.join("Code - Insiders")],
                spots: vec![servers(from("COPILOT_HOME", home.join(".copilot")).join("mcp-config.json"))],
                ..Row::default()
            },
            Row {
                id: "windsurf",
                title: if renamed { "Devin Desktop (Windsurf)" } else { "Windsurf" },
                spots: renamed
                    .then(|| devin.join("mcp_config.json"))
                    .into_iter()
                    .chain([windsurf.join("mcp_config.json")])
                    .map(servers)
                    .collect(),
                signs: vec![devin, data.join("Devin"), data.join("Windsurf"), windsurf],
                ..Row::default()
            },
            Row {
                id: "claude-desktop",
                title: "Claude Desktop",
                signs: vec![data.join("Claude")],
                spots: vec![servers(data.join("Claude").join("claude_desktop_config.json"))],
                ..Row::default()
            },
            Row { id: "t3", title: "T3 Code", signs: vec![home.join(".t3")], ..Row::default() },
        ]
    }

    /// Where a command is. Some installers use a folder that is not on the PATH.
    fn which(&self, bin: &str) -> Option<PathBuf> {
        let path = self.var("PATH").unwrap_or_default();
        let others = [[".local", "bin"], [".claude", "local"], [".opencode", "bin"]].map(|[a, b]| self.home.join(a).join(b));
        let ends: &[&str] = if self.windows { &[".exe", ".cmd"] } else { &[""] };
        let folders = std::env::split_paths(&path).filter(|d| !d.as_os_str().is_empty()).chain(others);
        folders.flat_map(|d| ends.iter().map(move |end| d.join(format!("{bin}{end}")))).find(|f| f.exists())
    }

    /// Runs the command of a program and gives back what it prints.
    async fn run(&self, file: &Path, args: &[String]) -> Result<String> {
        static COLORS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\^_])").expect("a fixed pattern"));
        let mut command = self.command(file, args);
        // In the home folder, because some of them change something in the project they are started in.
        command.current_dir(&self.home).env_clear().envs(&self.env).stdin(Stdio::null()).kill_on_drop(true);
        let done = tokio::time::timeout(Duration::from_secs(60), command.output()).await;
        let done = done.map_err(|_| Error::new(format!("{} gave no answer for a minute", self.short(file))))?;
        let done = done.map_err(|e| Error::new(format!("{} does not start: {e}", self.short(file))))?;
        if done.status.success() {
            return Ok(String::from_utf8_lossy(&done.stdout).into_owned());
        }
        let said = [done.stderr, done.stdout].into_iter().find(|t| !t.is_empty());
        let said = said.map_or_else(|| done.status.to_string(), |t| String::from_utf8_lossy(&t).into_owned());
        let said = COLORS.replace_all(&said, "").split_whitespace().collect::<Vec<_>>().join(" ");
        Err(Error::new(js::slice(&said, 0, 300)))
    }

    /// On Windows most of them are .cmd files, which only cmd can start.
    fn command(&self, file: &Path, args: &[String]) -> Command {
        if !file.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd")) {
            let mut command = Command::new(file);
            command.args(args);
            quiet(&mut command);
            return command;
        }
        let name = file.to_string_lossy().into_owned();
        let words: Vec<_> = std::iter::once(&name).chain(args).map(|w| format!("\"{w}\"")).collect();
        let mut command = Command::new(self.var("ComSpec").unwrap_or_else(|| "cmd.exe".into()));
        command.args(["/d", "/s", "/c"]);
        as_it_is(&mut command, &format!("\"{}\"", words.join(" ")));
        quiet(&mut command);
        command
    }

    fn short(&self, file: &Path) -> String {
        let (file, home) = (file.to_string_lossy(), self.home.to_string_lossy());
        file.strip_prefix(&*home).map_or_else(|| file.to_string(), |rest| format!("~{rest}"))
    }

    /// Words as a line for the terminal
    fn line<'a>(&self, words: impl IntoIterator<Item = &'a String>) -> String {
        static PLAIN: LazyLock<Regex> = LazyLock::new(|| js::re(r"^[\w@+=:,./-]+$", ""));
        let word = |w: &String| match (PLAIN.is_match(w), self.windows) {
            (true, _) => w.clone(),
            (_, true) => format!("\"{w}\""),
            _ => format!("'{}'", w.replace('\'', r"'\''")),
        };
        words.into_iter().map(word).collect::<Vec<_>>().join(" ")
    }

    /// The words that add the entry with the command of a program. Nothing if it has no command for that.
    async fn add(&self, row: &Row) -> Result<Option<Vec<String>>> {
        let (name, s) = (self.o.name.as_str(), &self.start);
        let (first, then): (Vec<&str>, _) = match row.id {
            "claude" => (vec!["mcp", "add", "--scope", "user", name, "--"], s.words()),
            "codex" => (vec!["mcp", "add", name, "--"], s.words()),
            "gemini" => (vec!["mcp", "add", "--scope", "user", name, &s.command, "--"], s.args.clone()),
            // Version 1 does not know --global, because it always means it.
            "opencode" => match self.version(row).await? > 1 {
                true => (vec!["mcp", "add", name, "--global", "--"], s.words()),
                false => (vec!["mcp", "add", name, "--"], s.words()),
            },
            _ => return Ok(None),
        };
        Ok(Some(first.into_iter().map(String::from).chain(then).collect()))
    }

    /// The first number of the version, 0 if the command is not there
    async fn version(&self, row: &Row) -> Result<u32> {
        let Some(file) = &row.file else { return Ok(0) };
        let text = self.run(file, &["--version".into()]).await?;
        let digits: String = text.trim_start().chars().take_while(char::is_ascii_digit).collect();
        Ok(digits.parse().unwrap_or(0))
    }

    /// The words that take the entry out again. opencode has none for that.
    fn remove(&self, row: &Row) -> Option<Vec<String>> {
        let name = self.o.name.as_str();
        let words = match row.id {
            "claude" | "gemini" => vec!["mcp", "remove", "--scope", "user", name],
            "codex" => vec!["mcp", "remove", name],
            _ => return None,
        };
        Some(words.into_iter().map(String::from).collect())
    }

    /// What `--print` says about one program
    async fn instructions(&self, row: &Row) -> Result<String> {
        let call = if self.o.remove { self.remove(row) } else { self.add(row).await? };
        let (Some(call), Some(bin)) = (call, row.bin) else { return Ok(self.by_hand(row, None)) };
        let line = self.line([&bin.to_string()].into_iter().chain(&call));
        let more = row.toml.as_ref().filter(|_| !self.o.remove).map(|toml| {
            let place = format!("[mcp_servers.{}] in {}", self.o.name, self.short(toml));
            format!("\n  Then put this line below {place}, because Codex stops a tool after a minute:\n    {PATIENCE}")
        });
        Ok(format!("  {line}{}", more.unwrap_or_default()))
    }

    /// The entry as it is now
    async fn now(&self, row: &Row, spot: Option<&Spot>) -> Result<Option<Value>> {
        let Some(toml) = &row.toml else { return spot.map_or(Ok(None), entry) };
        let head = format!("[mcp_servers.{}]", self.o.name);
        if !read(toml)?.lines().any(|l| l.trim_start().starts_with(&head)) {
            return Ok(None);
        }
        match &row.file {
            Some(file) => self.asked(file).await.map(Some),
            None => Ok(Some(json!({}))),
        }
    }

    /// The entry as Codex itself reads it
    async fn asked(&self, file: &Path) -> Result<Value> {
        let said = self.run(file, &["mcp", "get", &self.o.name, "--json"].map(String::from)).await?;
        let mut all: Value = serde_json::from_str(&said)?;
        Ok(all["transport"].take())
    }

    async fn plan(&self, row: Row) -> Plan {
        let failed = |e: Error| Plan { state: State::Failed, why: Some(e.text), ..Plan::default() };
        let plan = self.look(&row).await.unwrap_or_else(failed);
        Plan { row, ..plan }
    }

    /// What has to happen for this program. The row itself is filled in by `plan`.
    async fn look(&self, row: &Row) -> Result<Plan> {
        let mut spot = row.spots.first();
        for s in &row.spots {
            if entry(s)?.is_some_and(|v| there(&v)) {
                spot = Some(s);
                break;
            }
        }
        let now = self.now(row, spot).await?.filter(there);
        let plan = Plan { spot: spot.cloned(), ..Plan::default() };
        let hand = |why: String| Plan { state: State::ByHand, why: Some(why), spot: spot.cloned(), ..Plan::default() };
        if row.id == "t3" {
            return Ok(hand("it has no command for this".into()));
        }
        if self.o.remove && now.is_none() {
            return Ok(Plan { state: State::Not, ..plan });
        }
        if !self.o.remove && now.as_ref().is_some_and(|now| words_of(now) == self.start.words()) {
            return Ok(Plan { state: State::Already, ..plan });
        }
        if row.has_command(self.o.remove) {
            let bin = row.bin.unwrap_or_default();
            if row.file.is_none() {
                return Ok(hand(format!("the command {bin} was not found")));
            }
            if !self.o.remove && now.as_ref().is_some_and(has_settings) {
                return Ok(hand("there is an entry with settings of yours in it, and a new one would lose them".into()));
            }
            // Claude Code does not replace an entry, the others do.
            let first = if self.o.remove || (now.is_some() && row.id == "claude") { self.remove(row) } else { None };
            let then = if self.o.remove { None } else { self.add(row).await? };
            let calls: Vec<_> = first.into_iter().chain(then).collect();
            let lines: Vec<_> = calls.iter().map(|call| self.line([&bin.to_string()].into_iter().chain(call))).collect();
            return Ok(Plan { how: format!("runs {}", lines.join(" and ")), calls, ..plan });
        }
        let Some(spot) = spot else { return Ok(plan) };
        let file = self.short(&spot.file);
        let entry = (!self.o.remove).then(|| merged(row.shape(&self.start), now, self.start.json()));
        if edit(&read(&spot.file)?, &spot.path, entry.as_ref()).is_none() {
            return Ok(hand(format!("{file} has comments or a mistake in it")));
        }
        Ok(Plan { how: format!("{} {file}", if self.o.remove { "takes it out of" } else { "writes it into" }), entry, ..plan })
    }

    fn tell_plans(&self, found: &[Plan], missing: &[Row], width: usize) {
        if !found.is_empty() {
            let start = self.line(&self.start.words());
            let how = if self.o.remove { String::new() } else { format!(". They will start {} with: {start}", self.title) };
            self.say(&format!("Found on this computer{how}"));
        }
        for p in found {
            let text = match &p.why {
                _ if !p.how.is_empty() => p.how.clone(),
                Some(why) => format!("{}, because {why}", p.state.as_str()),
                None => format!("is {}", p.state.as_str()),
            };
            self.say(&format!("  {:width$}  {text}", p.row.title));
        }
        if !missing.is_empty() {
            self.say(&format!("Not found: {}", names(&missing.iter().map(|row| row.title).collect::<Vec<_>>())));
        }
    }

    /// The browser is large, and an AI does not wait long. So it comes now, and not with the first question.
    async fn fetch(&self) {
        let other = std::env::var("PACENOTE_ENGINE").is_ok_and(|kind| kind == "chrome");
        if other || !has_lightpanda() || find_lightpanda().is_some() {
            return;
        }
        self.say("\nIts browser comes now, so that the first question does not have to wait for it.");
        match install_lightpanda(self.o.say.clone()).await {
            Ok(_) => self.say("The browser is ready."),
            Err(e) => self.say(&format!("{} Otherwise it comes with the first question.", e.text)),
        }
    }

    /// Asks once for all of them
    async fn may(&self) -> bool {
        let answer = match &self.o.ask {
            Some(ask) => ask(format!("{}? [Y/n] ", if self.o.remove { "Take it out" } else { "Connect them" })).await,
            None => "no".into(),
        };
        let yes = matches!(js::trim(&answer).to_lowercase().as_str(), "" | "y" | "yes");
        if !yes {
            self.say(&format!("Nothing was changed.{}", if self.o.ask.is_some() { "" } else { " Add --yes to do it." }));
        }
        yes
    }

    async fn carry_out(&self, p: &mut Plan, width: usize) {
        match self.go(p).await {
            Ok(copy) => {
                p.copy = copy;
                p.state = if self.o.remove { State::Removed } else { State::Connected };
            }
            Err(e) => {
                p.state = State::Failed;
                p.why = Some(e.text);
            }
        }
        let copy = p.copy.as_ref().and_then(|f| f.file_name()).map(|f| f.to_string_lossy().into_owned());
        let text = match (&p.why, copy) {
            (Some(why), _) => format!("did not work: {why}"),
            (_, Some(copy)) => format!("{}. A copy of the old file is next to it: {copy}", p.state.as_str()),
            _ => p.state.as_str().to_string(),
        };
        self.say(&format!("  {:width$}  {text}", p.row.title));
    }

    async fn go(&self, p: &Plan) -> Result<Option<PathBuf>> {
        if let (Some(spot), true) = (&p.spot, p.calls.is_empty()) {
            let text = edit(&read(&spot.file)?, &spot.path, p.entry.as_ref());
            let text = text.ok_or_else(|| Error::new(format!("{} has just changed", self.short(&spot.file))))?;
            return write(&spot.file, &text);
        }
        let Some(file) = &p.row.file else { return Ok(None) };
        for call in &p.calls {
            self.run(file, call).await?;
        }
        if let (Some(toml), false) = (&p.row.toml, self.o.remove) {
            self.patient(toml, file).await?;
        }
        Ok(None)
    }

    /// Gives Codex more patience with the tool. `codex mcp add` has no option for that.
    async fn patient(&self, toml: &Path, file: &Path) -> Result<()> {
        let text = read(toml)?;
        let head = format!("[mcp_servers.{}]", self.o.name);
        let mut end = 0;
        let found = text.split_inclusive('\n').any(|line| {
            end += line.len();
            line.ends_with('\n') && line.trim() == head
        });
        let mut own = text[end..].lines().map(str::trim_start).take_while(|l| !l.starts_with('['));
        if !found || own.any(|l| l.starts_with("tool_timeout_sec")) {
            return Ok(());
        }
        fs::write(toml, format!("{}{PATIENCE}\n{}", &text[..end], &text[end..]))?;
        // These are the settings of somebody else, so they have to be readable for Codex afterwards.
        if self.asked(file).await.is_err() {
            fs::write(toml, text)?;
        }
        Ok(())
    }

    /// What a person has to do if this command does not do it
    fn by_hand(&self, row: &Row, spot: Option<&Spot>) -> String {
        let (name, s) = (&self.o.name, &self.start);
        if row.id == "t3" {
            return match self.o.remove {
                true => format!("  Delete {name} in its settings, if you have added it there."),
                false => {
                    format!("  Add an MCP server in its settings. Name: {name}. Command: {}. Arguments: {}", s.command, s.args.join(" "))
                }
            };
        }
        let (file, what, text) = match (&row.toml, spot.or(row.spots.first())) {
            (Some(toml), _) => {
                let head = format!("[mcp_servers.{name}]");
                let text = format!("{head}\ncommand = {}\nargs = {}\n{PATIENCE}", json!(s.command), json!(s.args));
                (toml, head, text)
            }
            (_, Some(spot)) => (&spot.file, format!("\"{name}\""), pretty(&nested(&spot.path, row.shape(s)), "  ", "\n")),
            _ => return String::new(),
        };
        let file = self.short(file);
        if self.o.remove {
            return format!("  Delete {what} in {file}");
        }
        let lines: Vec<_> = text.lines().map(|l| format!("    {l}")).collect();
        format!("  Put this into {file}:\n{}", lines.join("\n"))
    }

    fn tell_end(&self, found: &[Plan], missing: &[Row], fresh: &[&str]) {
        for p in found.iter().filter(|p| matches!(p.state, State::ByHand | State::Failed)) {
            self.say(&format!("\n{}, by hand:\n{}", p.row.title, self.by_hand(&p.row, p.spot.as_ref())));
        }
        for row in missing.iter().filter(|_| !self.o.only.is_empty()) {
            self.say(&format!("\n{}, by hand:\n{}", row.title, self.by_hand(row, None)));
        }
        let title = &self.title;
        let joined = found.iter().filter(|p| matches!(p.state, State::Connected | State::Already));
        let joined: Vec<_> = joined.map(|p| p.row.title).collect();
        let again = match fresh.len() {
            0 => "",
            1 => " Close it completely and start again.",
            _ => " Close them completely and start again.",
        };
        if self.o.remove {
            self.say(&match fresh.is_empty() {
                true => "\nThere is nothing to take out.".to_string(),
                false => format!("\n{title} is no longer in {}.{again}", names(fresh)),
            });
        } else if !joined.is_empty() {
            let ask = if self.o.example.is_empty() { String::new() } else { format!("\nThen ask your AI: \"{}\"", self.o.example) };
            self.say(&format!("\nConnected with {title}: {}.{again}{ask}", names(&joined)));
        } else if self.o.only.is_empty() {
            let start = self.line(&self.start.words());
            self.say(&format!("\nAny other program that can use MCP servers starts {title} with: {start}"));
        }
    }
}

/// With a full path if possible: a program started from the dock does not know the PATH of the terminal.
fn starter(o: &Connect, windows: bool) -> Start {
    static CACHE: LazyLock<Regex> = LazyLock::new(|| js::re(r"[\\/]_npx[\\/]", ""));
    static PROJECT: LazyLock<Regex> = LazyLock::new(|| js::re(r"^(.*?)[\\/]node_modules[\\/]", ""));
    static CELLAR: LazyLock<Regex> = LazyLock::new(|| js::re(r"/Cellar/([^/]+)/[^/]+/", ""));
    let args = if o.args.is_empty() { vec!["mcp".to_string()] } else { o.args.clone() };
    let bin = o.bin.clone().or_else(|| std::env::current_exe().ok()).unwrap_or_default();
    let bin = std::path::absolute(&bin).unwrap_or(bin);
    let text = bin.to_string_lossy();
    // What npx has fetched is cleaned up some day, and so is the node_modules of a project. A global one has no package.json next to it.
    let project = PROJECT.captures(&text).is_some_and(|m| Path::new(&m[1]).join("package.json").exists());
    if o.npx || project || CACHE.is_match(&text) || !bin.exists() {
        let npx = ["npx", "-y", &o.name].map(String::from).into_iter().chain(args);
        return match windows {
            true => Start { command: "cmd".into(), args: std::iter::once("/c".to_string()).chain(npx).collect() },
            false => Start { command: "npx".into(), args: npx.skip(1).collect() },
        };
    }
    // Homebrew deletes the folder of a version when the next one comes. Its folder `opt` always leads to the one in use.
    let lasting = CELLAR.replace(&text, "/opt/$1/");
    let command = if Path::new(&*lasting).exists() { lasting.into_owned() } else { text.into_owned() };
    Start { command, args }
}

/// cmd wants its line exactly like this, without the marks that are usual for other programs.
fn as_it_is(command: &mut Command, line: &str) {
    #[cfg(windows)]
    command.raw_arg(line);
    #[cfg(not(windows))]
    command.arg(line);
}

/// No black window that opens for a moment
fn quiet(command: &mut Command) {
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    #[cfg(not(windows))]
    let _ = command;
}

/// "Codex, Cursor and VS Code"
fn names(list: &[&str]) -> String {
    match list {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => list.concat(),
    }
}

/// An empty text if there is no such file
fn read(file: &Path) -> Result<String> {
    if file.exists() { Ok(fs::read_to_string(file)?) } else { Ok(String::new()) }
}

/// Is this an entry at all?
fn there(v: &Value) -> bool {
    !matches!(v, Value::Null | Value::Bool(false)) && *v != "" && *v != 0
}

/// The entry in a settings file. This only looks, so comments and commas too many do not matter.
fn entry(spot: &Spot) -> Result<Option<Value>> {
    const STRING: &str = r#""[^"\\]*(?:\\.[^"\\]*)*""#;
    static COMMENT: LazyLock<Regex> = LazyLock::new(|| js::re(&format!(r"({STRING})|//.*|/\*[^]*?\*/"), ""));
    static COMMA: LazyLock<Regex> = LazyLock::new(|| js::re(&format!(r"({STRING})|,(\s*[}}\]])"), ""));
    let text = read(&spot.file)?;
    let all = serde_json::from_str(&text).or_else(|_| {
        let plain = COMMENT.replace_all(&text, "$1");
        serde_json::from_str(&COMMA.replace_all(&plain, "$1$2"))
    });
    let all: Value = all.unwrap_or_default();
    Ok(spot.path.iter().try_fold(&all, |v, key| v.get(key)).cloned())
}

/// Command and arguments of an entry in one list. Some programs have them in one list anyway.
fn words_of(entry: &Value) -> Vec<Value> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_else(|| vec![v.clone()]);
    let mut words = list(entry.get("command").unwrap_or(&Value::Null));
    words.extend(entry.get("args").filter(|v| there(v)).map(list).unwrap_or_default());
    words
}

fn has_settings(entry: &Value) -> bool {
    let env = entry.get("env").filter(|v| there(v)).or_else(|| entry.get("environment"));
    env.and_then(Value::as_object).is_some_and(|env| !env.is_empty())
}

/// What the owner has set stays, only the start is new.
fn merged(shape: Value, now: Option<Value>, start: Value) -> Value {
    let mut all = Map::new();
    for part in [Some(shape), now, Some(start)].into_iter().flatten() {
        if let Value::Object(part) = part {
            all.extend(part);
        }
    }
    Value::Object(all)
}

/// `{ first: { second: value } }`
fn nested(path: &[String], value: Value) -> Value {
    path.iter().rev().fold(value, |inside, key| Value::Object(Map::from_iter([(key.clone(), inside)])))
}

/// The local time as 2026-12-31-01-36-12, which sorts well.
fn clock() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) as _;
    // SAFETY: a tm of zeros is a valid one, and both functions only write into it.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        #[cfg(unix)]
        libc::localtime_r(&now, &mut tm);
        #[cfg(windows)]
        libc::localtime_s(&mut tm, &now);
        tm
    };
    let (year, month) = (tm.tm_year + 1900, tm.tm_mon + 1);
    format!("{year}-{month:02}-{:02}-{:02}-{:02}-{:02}", tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// Writes in one go: whoever reads the file at that moment sees all of the old one or all of the new one.
/// Gives back the copy of the old one.
fn write(file: &Path, text: &str) -> Result<Option<PathBuf>> {
    let real = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf()); // a link stays a link
    let next_to = |end: String| PathBuf::from(format!("{}.{end}", real.display()));
    let copy = real.exists().then(|| next_to(format!("{}.bak", clock())));
    let half = next_to(format!("{}.tmp", std::process::id()));
    if let Some(folder) = real.parent() {
        fs::create_dir_all(folder)?;
    }
    let swap = || -> io::Result<()> {
        if let Some(copy) = &copy {
            fs::copy(&real, copy)?;
            fs::copy(&real, &half)?; // only for its permissions
        }
        fs::write(&half, text)?;
        fs::rename(&half, &real)
    };
    let done = swap();
    if done.is_err() {
        let _ = fs::remove_file(&half);
    }
    done?;
    Ok(copy)
}

/// Where a value stands in a JSON text. What is inside is only kept for objects.
struct Span {
    from: usize,
    to: usize,
    inside: Vec<Member>,
}

struct Member {
    key: String,
    begin: usize,
    value: Span,
}

/// Finds out where each value stands. The text has been read as JSON before, so no mistakes are expected here.
struct Finder<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Finder<'a> {
    /// The next sign or word, and where it begins
    fn word(&mut self) -> (&'a str, usize) {
        let bytes = self.text.as_bytes();
        let mark = |b: &u8| b"{}[],:".contains(b);
        let mut i = self.at;
        while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        let from = i;
        match bytes.get(i) {
            Some(b'"') => {
                i += 1;
                while bytes.get(i).is_some_and(|b| *b != b'"') {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            Some(b) if mark(b) => i += 1,
            _ => {
                while bytes.get(i).is_some_and(|b| !b.is_ascii_whitespace() && !mark(b)) {
                    i += 1;
                }
            }
        }
        self.at = i.min(bytes.len());
        (&self.text[from..self.at], from)
    }

    fn value(&mut self) -> Span {
        let (word, from) = self.word();
        self.whole(word, from)
    }

    /// The value that begins with this word
    fn whole(&mut self, word: &str, from: usize) -> Span {
        let mut inside = Vec::new();
        let list = word == "[";
        if !list && word != "{" {
            return Span { from, to: self.at, inside };
        }
        loop {
            match self.word() {
                ("}" | "]" | "", _) => break,
                (",", _) => {}
                (next, begin) if list => drop(self.whole(next, begin)),
                (key, begin) => {
                    let key = serde_json::from_str(key).unwrap_or_default();
                    self.word(); // the colon
                    inside.push(Member { key, begin, value: self.value() });
                }
            }
        }
        Span { from, to: self.at, inside }
    }
}

/// `JSON.stringify(v, null, step)`, with `edge` in front of every line but the first
fn pretty(v: &Value, step: &str, edge: &str) -> String {
    // JavaScript takes no more than ten signs.
    js::json(v, js::slice(step, 0, 10)).replace('\n', edge)
}

/// A JSON text with `value` at `path`, or without what stands there. Nothing else is touched, not even a space.
fn put(text: &str, path: &[String], value: Option<&Value>) -> String {
    static STEP: LazyLock<Regex> = LazyLock::new(|| js::re(r"\n([ \t]+)\S", ""));
    let step = STEP.captures(text).map_or("  ", |m| m.get(1).map_or("", |s| s.as_str()));
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let margin = |i: usize| {
        let line = &text[text[..i].rfind('\n').map_or(0, |n| n + 1)..];
        &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
    };
    let root = Finder { text, at: 0 }.value();
    let (mut node, mut up, mut nr, mut i) = (&root, &root, 0, 0);
    while let Some(n) = path.get(i).and_then(|key| node.inside.iter().rposition(|m| m.key == *key)) {
        (up, nr) = (node, n);
        node = &node.inside[n].value;
        i += 1;
    }
    let Some(value) = value else {
        if i < path.len() {
            return text.to_string();
        }
        let (from, to) = match (nr, up.inside.get(1)) {
            (1.., _) => (up.inside[nr - 1].value.to, node.to),
            (_, Some(next)) => (up.inside[0].begin, next.begin),
            _ => (up.from + 1, up.to - 1),
        };
        return format!("{}{}", &text[..from], &text[to..]);
    };
    if i == path.len() {
        let edge = format!("{nl}{}", margin(up.inside[nr].begin));
        return format!("{}{}{}", &text[..node.from], pretty(value, step, &edge), &text[node.to..]);
    }
    let key = json!(path[i]);
    let all = nested(&path[i + 1..], value.clone());
    let Some(last) = node.inside.last() else {
        let edge = format!("{nl}{}{step}", margin(node.from));
        let line = format!("{edge}{key}: {}", pretty(&all, step, &edge));
        return format!("{}{line}{nl}{}{}", &text[..node.from + 1], margin(node.from), &text[node.to - 1..]);
    };
    let (before, after) = (&text[..last.value.to], &text[last.value.to..]);
    // An object on one line gets it on the same line.
    if !text[node.from..node.to].contains('\n') {
        return format!("{before}, {key}: {all}{after}");
    }
    let edge = format!("{nl}{}", margin(last.begin));
    format!("{before},{edge}{key}: {}{after}", pretty(&all, step, &edge))
}

/// The new text of a settings file with `value` at `path`, without what stands there if there is no value.
/// Nothing if the file is not plain JSON or not built as expected.
pub fn edit(text: &str, path: &[String], value: Option<&Value>) -> Option<String> {
    let old = if js::trim(text).is_empty() { "{}\n" } else { text };
    let mut want: Value = serde_json::from_str(old).ok()?;
    let (last, above) = path.split_last()?;
    let mut room = &mut want;
    for key in above {
        room = room.as_object_mut()?.entry(key).or_insert_with(|| json!({}));
    }
    let room = room.as_object_mut()?;
    match value {
        Some(v) => drop(room.insert(last.clone(), v.clone())),
        None => drop(room.shift_remove(last)),
    }
    let now = put(old, path, value);
    // These are other people's settings, so two ways to the same result have to agree.
    (serde_json::from_str::<Value>(&now).ok()? == want).then_some(now)
}
