//! `setup` on made-up computers: a home folder, some commands, some settings.
#![cfg(unix)]

use futures_util::FutureExt;
use indexmap::IndexMap;
use pacenote::setup::{Connect, Connected, State, connect, edit};
use serde_json::{Map, Value, json};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::{env, fs};

/// Made-up commands. They write down how they were called and keep their entries like the real ones:
/// tried with claude 2.1.356, codex 0.179.0, gemini 0.59.0 and opencode 1.18.31.
const FAKE: &str = r#"#!/bin/sh
PATH=/usr/bin:/bin
me=${0##*/}
echo "$me $*" >> "$CALLS"
no() { printf '%s\n' "$*" >&2; exit 1; }
[ "$BROKEN" = "$me" ] && no "Error: the settings are
  not readable"
[ "$1" = --version ] && { echo "${OPENCODE:-1.18.31}"; exit; }
case " $* " in *" --global "*) [ "$me$OPENCODE" = opencode ] && no "opencode mcp add [name]";; esac
case $me in
  claude) file=.claude.json;; codex) file=.codex/config.toml;; gemini) file=.gemini/settings.json;; opencode) file=.config/opencode/opencode.jsonc;;
esac
file=$HOME/$file
what=$2
name= command= args=
shift 2
for word; do
  case $word in --|--global|--json|--scope|user) continue;; esac
  if [ -z "$name" ]; then name=$word
  elif [ -z "$command" ]; then command="\"$word\""
  else args="$args${args:+,}\"$word\""; fi
done
mkdir -p "$(dirname "$file")"
if [ "$what" = get ]; then
  one=$(sed -n 's/^command = //p' "$file" | tail -1) all=$(sed -n 's/^args = //p' "$file" | tail -1)
  echo "{\"name\":\"$name\",\"transport\":{\"type\":\"stdio\",\"command\":$one,\"args\":$all,\"env\":null}}"
  exit
fi
if [ "$me$what" = claudeadd ] && grep -q "\"$name\"" "$file" 2>/dev/null; then no "MCP server $name already exists in user config"; fi
case $me$what in
  codexadd) printf '[mcp_servers.%s]\ncommand = %s\nargs = [%s]\n' "$name" "$command" "$args" > "$file";;
  codexremove) : > "$file";;
  opencodeadd)
    entry="{\"$name\":{\"type\":\"local\",\"command\":[$command,$args]}}"
    if [ -n "$OPENCODE" ]; then entry="{\"servers\":$entry}"; fi
    echo "{\"mcp\":$entry}" > "$file";;
  *add) echo "{\"mcpServers\":{\"$name\":{\"command\":$command,\"args\":[$args]}}}" > "$file";;
  *remove) echo '{"mcpServers":{}}' > "$file";;
esac
echo done
"#;

static NR: AtomicUsize = AtomicUsize::new(0);
const COMMANDS: [&str; 4] = ["claude", "codex", "gemini", "opencode"];
const MAC: &str = "Library/Application Support";
const WINDOWS: &str = "AppData/Roaming";
const CODEX: &str = "[mcp_servers.pacenote]\ncommand = \"npx\"\nargs = [\"-y\",\"pacenote\",\"mcp\"]\n";

fn npx() -> Value {
    json!({ "command": "npx", "args": ["-y", "pacenote", "mcp"] })
}

fn put(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

fn program(file: &Path, text: &str) {
    put(file, text);
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A computer of its own. It is gone when the test is over.
struct Machine {
    root: PathBuf,
    home: PathBuf,
    env: IndexMap<String, String>,
    platform: &'static str,
    said: Arc<Mutex<String>>,
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Machine {
    fn new(platform: &'static str, commands: &[&str]) -> Machine {
        let nr = NR.fetch_add(1, Ordering::Relaxed);
        let root = fs::canonicalize(env::temp_dir()).unwrap().join(format!("pacenote-setup-{}-{nr}", std::process::id()));
        let (home, bin, calls) = (root.join("home dir"), root.join("bin"), root.join("calls.txt"));
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&bin).unwrap();
        put(&calls, "");
        for c in commands {
            program(&bin.join(c), FAKE);
        }
        let text = |p: &Path| p.to_str().unwrap().to_string();
        let env = [("PATH", text(&bin)), ("HOME", text(&home)), ("CALLS", text(&calls))];
        let env = env.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        Machine { root, home, env, platform, said: Arc::default() }
    }

    fn folder(self, f: &str) -> Self {
        fs::create_dir_all(self.home.join(f)).unwrap();
        self
    }

    fn file(self, f: &str, text: &str) -> Self {
        put(&self.home.join(f), text);
        self
    }

    fn with(mut self, name: &str, value: &str) -> Self {
        self.env.insert(name.into(), value.into());
        self
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.root.join("calls.txt")).unwrap().lines().map(String::from).collect()
    }

    fn read(&self, f: &str) -> String {
        fs::read_to_string(self.home.join(f)).unwrap()
    }

    fn json(&self, f: &str) -> Value {
        serde_json::from_str(&self.read(f)).unwrap()
    }

    /// Every file with its text, to see that nothing has changed.
    fn all(&self) -> Vec<(PathBuf, String)> {
        let mut files = Vec::new();
        let mut folders = vec![self.home.clone()];
        while let Some(folder) = folders.pop() {
            for f in fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()) {
                if f.is_dir() { folders.push(f) } else { files.push((f.clone(), fs::read_to_string(f).unwrap())) }
            }
        }
        files.sort();
        files
    }

    /// The usual options, ready to be changed
    fn options(&self) -> Connect {
        let said = self.said.clone();
        said.lock().unwrap().clear();
        Connect {
            name: "pacenote".into(),
            title: "Pacenote".into(),
            bin: Some(self.root.join("nowhere/pacenote")),
            yes: true,
            platform: self.platform.into(),
            home: Some(self.home.clone()),
            env: Some(self.env.clone()),
            say: Some(Arc::new(move |t| *said.lock().unwrap() += &format!("{t}\n"))),
            ..Connect::default()
        }
    }

    async fn setup(&self) -> Connected {
        connect(self.options()).await.unwrap()
    }

    async fn remove(&self) -> Connected {
        connect(Connect { remove: true, ..self.options() }).await.unwrap()
    }

    fn said(&self) -> String {
        self.said.lock().unwrap().clone()
    }

    #[track_caller]
    fn told(&self, pattern: &str) {
        let said = self.said();
        assert!(regex::Regex::new(pattern).unwrap().is_match(&said), "not said: {pattern}\n{said}");
    }
}

fn states(r: &Connected) -> Vec<(&str, State)> {
    r.programs.iter().map(|p| (p.id, p.state)).collect()
}

fn only_states(r: &Connected) -> Vec<State> {
    r.programs.iter().map(|p| p.state).collect()
}

/// Eight times the same, and T3 Code by hand
fn eight(state: State) -> Vec<State> {
    let mut all = vec![state; 8];
    all.push(State::ByHand);
    all
}

async fn once_and_out_again(platform: &'static str, data: &str) {
    let desktop = format!("{data}/Claude/claude_desktop_config.json");
    let others = "{\n    \"mcpServers\": {\n        \"files\": { \"command\": \"npx\", \"args\": [\"-y\", \"files\"] }\n    },\n    \"size\": 1.0\n}\n";
    let m = Machine::new(platform, &COMMANDS).folder(&format!("{data}/Code")).folder(&format!("{data}/Windsurf")).folder(".t3");
    let m = m.file(".cursor/mcp.json", others).file(&desktop, "{}");
    let one = connect(Connect { example: "use pacenote".into(), ..m.options() }).await.unwrap();
    assert!(one.ok);
    let ids = ["claude", "codex", "gemini", "opencode", "cursor", "vscode", "windsurf", "claude-desktop", "t3"];
    assert_eq!(states(&one), ids.into_iter().zip(eight(State::Connected)).collect::<Vec<_>>());
    let calls = [
        "opencode --version",
        "claude mcp add --scope user pacenote -- npx -y pacenote mcp",
        "codex mcp add pacenote -- npx -y pacenote mcp",
        "codex mcp get pacenote --json", // looks whether Codex can still read its settings
        "gemini mcp add --scope user pacenote npx -- -y pacenote mcp",
        "opencode mcp add pacenote -- npx -y pacenote mcp",
    ];
    assert_eq!(m.calls(), calls);
    let typed = json!({ "type": "stdio", "command": "npx", "args": ["-y", "pacenote", "mcp"] });
    assert_eq!(m.json(".cursor/mcp.json")["mcpServers"]["pacenote"], typed);
    let kept = &others[..others.find(" }\n").unwrap() + 2];
    assert!(m.read(".cursor/mcp.json").starts_with(kept), "the other server stays as it was written");
    let mut copilot = typed.clone();
    copilot["tools"] = json!(["*"]);
    assert_eq!(m.json(".copilot/mcp-config.json"), json!({ "mcpServers": { "pacenote": copilot } }));
    assert_eq!(m.json(".codeium/windsurf/mcp_config.json"), json!({ "mcpServers": { "pacenote": npx() } }));
    assert_eq!(m.json(&desktop), json!({ "mcpServers": { "pacenote": npx() } }));
    let patient = CODEX.replace("]\nc", "]\ntool_timeout_sec = 600\nc");
    assert_eq!(m.read(".codex/config.toml"), patient, "one minute is too short for a whole task");
    let copy = one.programs.iter().find(|p| p.id == "cursor").and_then(|p| p.copy.clone()).unwrap();
    assert_eq!(copy.parent().unwrap(), m.home.join(".cursor"));
    assert_eq!(fs::read_to_string(copy).unwrap(), others);
    m.told(
        "Connected with Pacenote: Claude Code, Codex, .* and Claude Desktop\\. Close them completely and start again\\.\nThen ask your AI: \"use pacenote\"",
    );
    m.told("T3 Code, by hand:\n.*Name: pacenote\\. Command: npx\\. Arguments: -y pacenote mcp");

    let before = m.all();
    assert_eq!(only_states(&m.setup().await), eight(State::Already));
    m.told("Cursor +is already connected");
    assert_eq!(m.all(), before);
    assert_eq!(m.calls()[6..], ["codex mcp get pacenote --json"]);

    assert_eq!(only_states(&m.remove().await), eight(State::Removed));
    assert_eq!(m.read(".cursor/mcp.json"), others);
    assert_eq!(m.json(&desktop), json!({ "mcpServers": {} }));
    let left = (m.json(".claude.json"), m.read(".codex/config.toml"), m.json(".config/opencode/opencode.jsonc"));
    assert_eq!(left, (json!({ "mcpServers": {} }), String::new(), json!({ "mcp": {} })));
    assert_eq!(only_states(&m.remove().await), eight(State::Not));
    assert!(!m.all().iter().any(|(f, _)| f.extension().is_some_and(|e| e == "tmp")));
}

#[tokio::test]
async fn connects_every_program_once_and_takes_it_out_again_on_a_mac() {
    once_and_out_again("darwin", MAC).await;
}

#[tokio::test]
async fn connects_every_program_once_and_takes_it_out_again_on_linux() {
    once_and_out_again("linux", ".config").await;
}

/// Other folders, npx through cmd, and commands that are .cmd files
#[tokio::test]
async fn windows() {
    let m = Machine::new("win32", &[]);
    let m = ["Claude", "Devin", "Code"].iter().fold(m, |m, f| m.folder(&format!("{WINDOWS}/{f}")));
    let bin = m.root.join("bin");
    // On Windows cmd.exe does this part. Here a script stands in for it and shows what it gets.
    program(&bin.join("cmd.exe"), "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$CALLS\"\n");
    for f in ["claude", "claude.cmd", "gemini.cmd"] {
        put(&bin.join(f), "");
    }
    let (data, cmd) = (m.home.join(WINDOWS), bin.join("cmd.exe"));
    let m = m.with("APPDATA", data.to_str().unwrap()).with("ComSpec", cmd.to_str().unwrap());
    let found = ["claude", "gemini", "vscode", "windsurf", "claude-desktop"].map(|id| (id, State::Connected));
    assert_eq!(states(&m.setup().await), found);
    let file = |f: &str| bin.join(f).display().to_string();
    let calls = [
        format!(
            r#"/d /s /c ""{}" "mcp" "add" "--scope" "user" "pacenote" "--" "cmd" "/c" "npx" "-y" "pacenote" "mcp"""#,
            file("claude.cmd")
        ),
        format!(
            r#"/d /s /c ""{}" "mcp" "add" "--scope" "user" "pacenote" "cmd" "--" "/c" "npx" "-y" "pacenote" "mcp"""#,
            file("gemini.cmd")
        ),
    ];
    assert_eq!(m.calls(), calls);
    let start = json!({ "command": "cmd", "args": ["/c", "npx", "-y", "pacenote", "mcp"] });
    for f in ["Claude/claude_desktop_config.json", "devin/mcp_config.json"] {
        assert_eq!(m.json(&format!("{WINDOWS}/{f}"))["mcpServers"]["pacenote"], start);
    }
}

#[tokio::test]
async fn which_command_is_written_down() {
    let top = Machine::new("darwin", &[]);
    let inside = |f: &str| {
        let f = top.root.join(f);
        put(&f, "");
        f
    };
    let start = async |bin: &Path, more: Connect| {
        let m = Machine::new("darwin", &[]).folder(&format!("{MAC}/Claude"));
        connect(Connect { bin: Some(bin.into()), npx: more.npx, args: more.args, ..m.options() }).await.unwrap();
        m.json(&format!("{MAC}/Claude/claude_desktop_config.json"))["mcpServers"]["pacenote"].clone()
    };
    let usual = Connect::default;
    let cache = inside(".npm/_npx/a56377016be1d3ec/node_modules/pacenote/pacenote");
    assert_eq!(start(&cache, usual()).await, npx(), "out of the npx cache");
    assert_eq!(start(&top.root.join("nowhere"), usual()).await, npx(), "not found");
    let own = inside("bin/pacenote");
    assert_eq!(start(&own, Connect { npx: true, ..usual() }).await, npx(), "--npx");
    inside("project/package.json");
    // npm puts the program for this kind of computer into a package of its own, sometimes one inside the other.
    for f in ["project/node_modules/@pacenote/mac/pacenote", "project/node_modules/pacenote/node_modules/@pacenote/mac/pacenote"] {
        assert_eq!(start(&inside(f), usual()).await, npx(), "inside a project");
    }
    inside("global/lib/node_modules/pacenote/package.json");
    for bin in [own.clone(), inside("global/lib/node_modules/pacenote/node_modules/@pacenote/mac/pacenote")] {
        assert_eq!(start(&bin, usual()).await, json!({ "command": bin, "args": ["mcp"] }));
    }
    let more = Connect { args: vec!["mcp".into(), "--yes".into()], ..usual() };
    assert_eq!(start(&own, more).await, json!({ "command": own, "args": ["mcp", "--yes"] }));
    let brew = inside("homebrew/Cellar/pacenote/2.0.0/bin/pacenote");
    assert_eq!(start(&brew, usual()).await["command"], json!(brew), "no other way to it");
    let lasting = inside("homebrew/opt/pacenote/bin/pacenote");
    assert_eq!(start(&brew, usual()).await["command"], json!(lasting), "not a folder that goes away with the next version");
}

/// Nothing is written then, the lines are shown.
#[tokio::test]
async fn comments_mistakes_and_odd_files() {
    let f = ".cursor/mcp.json";
    let odd = [
        "{\n  // mine\n  \"mcpServers\": {}\n}\n",
        "{ \"mcpServers\": {}, }",
        "{ \"mcpServers\": ",
        "[]",
        "{ \"mcpServers\": [] }",
        "{ \"mcpServers\": \"x\" }",
        "{ \"mcpServers\": null }",
        "null",
    ];
    for text in odd {
        let m = Machine::new("darwin", &[]).file(f, text);
        let before = m.all();
        assert_eq!(states(&m.setup().await), [("cursor", State::ByHand)], "{text}");
        assert_eq!(m.all(), before, "{text}");
        m.told(r"~/\.cursor/mcp\.json has comments or a mistake in it");
        m.told("Put this into ~/\\.cursor/mcp\\.json:\n +\\{\n +\"mcpServers\": \\{\n +\"pacenote\": \\{");
    }
    // Somebody has pasted it by then.
    let text = format!(
        "{{\n  // see \"https://example.com\" /* not a comment */\n  \"mcpServers\": {{ \"pacenote\": {}, /* one */ }},\n}}",
        npx()
    );
    let m = Machine::new("darwin", &[]).file(f, &text);
    assert_eq!(states(&m.setup().await), [("cursor", State::Already)]);
    assert_eq!(states(&m.remove().await), [("cursor", State::ByHand)]);
    m.told(r#"Delete "pacenote" in ~/\.cursor/mcp\.json"#);
}

#[tokio::test]
async fn asks_once_and_does_nothing_without_a_yes() {
    let m = Machine::new("darwin", &["claude"]).folder(".cursor");
    let before = m.all();
    let r = connect(Connect { yes: false, ..m.options() }).await.unwrap();
    assert_eq!(states(&r), [("claude", State::Planned), ("cursor", State::Planned)]);
    m.told("runs claude mcp add --scope user pacenote -- npx -y pacenote mcp\n(?s:.*)writes it into ~/\\.cursor/mcp\\.json\n(?s:.*)Nothing was changed\\. Add --yes to do it\\.");
    let asked = Arc::new(Mutex::new(Vec::new()));
    let ask = |answer: &'static str| {
        let asked = asked.clone();
        let ask: pacenote::setup::Ask = Arc::new(move |q| {
            asked.lock().unwrap().push(q);
            async move { answer.to_string() }.boxed()
        });
        Connect { yes: false, ask: Some(ask), ..m.options() }
    };
    connect(ask("n")).await.unwrap();
    m.told("Nothing was changed\\.\n$");
    assert_eq!((m.all(), m.calls().len()), (before, 0));
    assert_eq!(*asked.lock().unwrap(), ["Connect them? [Y/n] "]);
    assert_eq!(states(&connect(ask("")).await.unwrap()), [("claude", State::Connected), ("cursor", State::Connected)]);
    connect(ask("")).await.unwrap();
    assert_eq!(asked.lock().unwrap().len(), 2, "the last time there was nothing to ask about");
}

#[tokio::test]
async fn an_older_entry_gets_the_new_command_and_keeps_the_settings_of_its_owner() {
    let old = |env: Value| {
        let entry = json!({ "command": "/old/node", "args": ["/old/pacenote.js", "mcp"], "env": env });
        format!("{:#}", json!({ "mcpServers": { "pacenote": entry } }))
    };
    let m = Machine::new("darwin", &["claude"]).file(".claude.json", &old(json!({})));
    let m = m.file(".cursor/mcp.json", &old(json!({ "KEY": "secret" })));
    assert_eq!(states(&m.setup().await), [("claude", State::Connected), ("cursor", State::Connected)]);
    let calls = ["claude mcp remove --scope user pacenote", "claude mcp add --scope user pacenote -- npx -y pacenote mcp"];
    assert_eq!(m.calls(), calls);
    let kept = json!({ "type": "stdio", "command": "npx", "args": ["-y", "pacenote", "mcp"], "env": { "KEY": "secret" } });
    assert_eq!(m.json(".cursor/mcp.json")["mcpServers"]["pacenote"], kept);
    let k = Machine::new("darwin", &["claude"]).file(".claude.json", &old(json!({ "KEY": "secret" })));
    assert_eq!(states(&k.setup().await), [("claude", State::ByHand)]);
    assert!(k.calls().is_empty() && !k.said().contains("secret"));
}

#[tokio::test]
async fn one_that_fails_does_not_stop_the_others() {
    let m = Machine::new("darwin", &["claude", "codex"]).folder(".cursor").with("BROKEN", "claude");
    let r = m.setup().await;
    assert!(!r.ok);
    assert_eq!(states(&r), [("claude", State::Failed), ("codex", State::Connected), ("cursor", State::Connected)]);
    m.told("Claude Code +did not work: Error: the settings are not readable\n(?s:.*)Claude Code, by hand:\n(?s:.*)Connected with Pacenote: Codex and Cursor\\.");
}

/// But only if it can still read its settings then.
#[tokio::test]
async fn codex_gets_more_time_for_a_task() {
    let other = "model = \"x\"\n\n[mcp_servers.other]\ncommand = \"a\"\ntool_timeout_sec = 5\n";
    let m = Machine::new("darwin", &["codex"]).file(".codex/config.toml", other);
    // The made-up Codex keeps nothing of the old file, so this one is written the way the real one leaves it.
    program(&m.root.join("bin/codex"), &FAKE.replace("\"$args\" > \"$file\";;", "\"$args\" >> \"$file\";;"));
    m.setup().await;
    assert_eq!(m.read(".codex/config.toml"), format!("{other}{}", CODEX.replace("]\nc", "]\ntool_timeout_sec = 600\nc")));
    let k = Machine::new("darwin", &["codex"]);
    let strict = "if [ \"$what\" = get ]; then\n  grep -q tool_timeout_sec \"$file\" && no cannot read it\n";
    program(&k.root.join("bin/codex"), &FAKE.replace("if [ \"$what\" = get ]; then\n", strict));
    assert_eq!(states(&k.setup().await), [("codex", State::Connected)]);
    assert_eq!(k.calls().len(), 2);
    assert_eq!(k.read(".codex/config.toml"), CODEX, "back to what Codex had written");
}

/// Also if they are not there
#[tokio::test]
async fn only_the_named_programs() {
    let m = Machine::new("darwin", &["claude", "codex"]).folder(".cursor");
    let only = |id: &str| connect(Connect { only: vec![id.into()], ..m.options() });
    assert_eq!(states(&only("codex").await.unwrap()), [("codex", State::Connected)]);
    let r = only("windsurf").await.unwrap();
    assert!(!r.ok && r.programs.is_empty());
    m.told("Not found: Windsurf\n\nWindsurf, by hand:\n +Put this into ~/\\.codeium/windsurf/mcp_config\\.json");
    let e = only("netscape").await.unwrap_err();
    assert!(e.text.starts_with("\"netscape\" is not one of the programs. They are: claude, codex"), "{e}");
}

/// Codex as an app only
#[tokio::test]
async fn settings_without_their_command() {
    let m = Machine::new("darwin", &[]).file(".codex/config.toml", "model = \"x\"\n# [mcp_servers.pacenote]\n");
    assert_eq!(states(&m.setup().await), [("codex", State::ByHand)]);
    m.told("the command codex was not found\n(?s:.*)Put this into ~/\\.codex/config\\.toml:\n +\\[mcp_servers\\.pacenote\\]\n +command = \"npx\"\n +args = \\[\"-y\",\"pacenote\",\"mcp\"\\]\n +tool_timeout_sec = 600\n");
    assert_eq!(states(&m.remove().await), [("codex", State::Not)]);
}

#[tokio::test]
async fn new_names_opencode_2_and_devin_desktop() {
    let m = Machine::new("darwin", &["opencode"]).folder(&format!("{MAC}/Devin")).folder(".codeium/windsurf").with("OPENCODE", "2.0.4");
    m.setup().await;
    assert_eq!(m.calls(), ["opencode --version", "opencode mcp add pacenote --global -- npx -y pacenote mcp"]);
    assert_eq!(m.json(".config/devin/mcp_config.json")["mcpServers"]["pacenote"], npx());
    assert!(!m.home.join(".codeium/windsurf/mcp_config.json").exists());
    m.told(r"Devin Desktop \(Windsurf\) +connected");
    assert_eq!(only_states(&m.setup().await), [State::Already, State::Already]);
    assert_eq!(only_states(&m.remove().await), [State::Removed, State::Removed]);
    assert_eq!(m.json(".config/opencode/opencode.jsonc"), json!({ "mcp": { "servers": {} } }));
}

#[tokio::test]
async fn links_and_permissions_of_a_settings_file_stay() {
    let m = Machine::new("darwin", &[]).file("dotfiles/mcp.json", "{}\n").folder(".cursor");
    let (real, link) = (m.home.join("dotfiles/mcp.json"), m.home.join(".cursor/mcp.json"));
    fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
    symlink(&real, &link).unwrap();
    let r = m.setup().await;
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(m.json("dotfiles/mcp.json")["mcpServers"]["pacenote"]["args"], npx()["args"]);
    for f in [&real, r.programs[0].copy.as_ref().unwrap()] {
        assert_eq!(fs::metadata(f).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

/// Made-up JSON, always the same
struct Dice(u64);

const ODD: [&str; 8] = ["x", "a \"quoted\" one", "{ [ , : ] }", "back\\slash", "new\nline", "// no comment", "ünï", ""];

impl Dice {
    fn throw(&mut self, n: u64) -> usize {
        self.0 = self.0 * 48271 % 2147483647;
        (self.0 % n) as usize
    }

    fn thing(&mut self, deep: usize) -> Value {
        match self.throw(if deep > 0 { 5 } else { 3 }) {
            0 => json!(self.throw(1000) as f64 / 8.0),
            1 => json!(ODD[self.throw(8)]),
            2 => [json!(true), json!(false), Value::Null][self.throw(3)].clone(),
            3 => (0..self.throw(4)).map(|_| self.thing(deep - 1)).collect(),
            _ => (0..self.throw(4)).map(|i| (format!("{}{i}", ODD[self.throw(8)]), self.thing(deep - 1))).collect::<Map<_, _>>().into(),
        }
    }

    /// The text of one made-up file
    fn write(&mut self, v: &Value) -> String {
        let step = ["", "  ", "    ", "\t"][self.throw(4)];
        let mut out = Vec::new();
        let form = serde_json::ser::PrettyFormatter::with_indent(step.as_bytes());
        serde::Serialize::serialize(v, &mut serde_json::Serializer::with_formatter(&mut out, form)).unwrap();
        let text = if step.is_empty() { v.to_string() } else { String::from_utf8(out).unwrap() };
        text.replace('\n', ["\n", "\r\n"][self.throw(2)]) + ["", "\n"][self.throw(2)]
    }
}

#[test]
fn one_entry_changes_in_a_text_and_everything_else_stays_to_the_last_space() {
    let path = ["mcpServers", "new"].map(String::from);
    let value = json!({ "command": "npx", "args": ["a \"b\" \\ {"] });
    let small = json!({ "command": "y" });
    assert_eq!(
        edit("{\r\n\t\"a\": 1\r\n}", &path, Some(&value)).unwrap(),
        "{\r\n\t\"a\": 1,\r\n\t\"mcpServers\": {\r\n\t\t\"new\": {\r\n\t\t\t\"command\": \"npx\",\r\n\t\t\t\"args\": [\r\n\t\t\t\t\"a \\\"b\\\" \\\\ {\"\r\n\t\t\t]\r\n\t\t}\r\n\t}\r\n}"
    );
    assert_eq!(
        edit(r#"{"mcpServers":{"old":{"command":"x"}}}"#, &path, Some(&small)).unwrap(),
        r#"{"mcpServers":{"old":{"command":"x"}, "new": {"command":"y"}}}"#
    );
    assert_eq!(edit("", &path, Some(&small)).unwrap(), "{\n  \"mcpServers\": {\n    \"new\": {\n      \"command\": \"y\"\n    }\n  }\n}\n");
    let mut dice = Dice(7);
    for _ in 0..400 {
        let mut servers = Map::from_iter([("one".to_string(), dice.thing(2))]);
        if dice.throw(2) > 0 {
            servers.insert("new".into(), json!({ "command": "old", "args": [] }));
        }
        if dice.throw(2) > 0 {
            servers.insert("two \"2\"".into(), dice.thing(3));
        }
        let mut data = Map::from_iter([("before".to_string(), dice.thing(3))]);
        if dice.throw(4) > 0 {
            data.insert("mcpServers".into(), servers.into());
        }
        if dice.throw(2) > 0 {
            data.insert("after".into(), dice.thing(3));
        }
        let old = data.get("mcpServers").cloned();
        let text = dice.write(&data.clone().into());
        let now = edit(&text, &path, Some(&value)).unwrap();
        let mut want = Value::from(data);
        want["mcpServers"]["new"] = value.clone();
        assert_eq!(serde_json::from_str::<Value>(&now).unwrap(), want);
        let had = old.as_ref().is_some_and(|o| o.get("new").is_some());
        if !had {
            let begin = text.bytes().zip(now.bytes()).take_while(|(a, b)| a == b).count();
            let end = text.bytes().rev().zip(now.bytes().rev()).take_while(|(a, b)| a == b).count();
            assert!(begin + end >= text.len(), "{text}\n{now}");
        }
        if old.is_some() && !had {
            assert_eq!(edit(&now, &path, None).unwrap(), text);
        }
    }
}

/// Runs the program itself. It sees nothing but the made-up computer, and that has no way to the internet.
fn command(m: &Machine, args: &[&str]) -> (Option<i32>, String, String) {
    let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_pacenote"));
    let out = c.arg("setup").args(args).env_clear().envs(&m.env).env("HTTPS_PROXY", "http://127.0.0.1:9").output().unwrap();
    (out.status.code(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

#[test]
fn the_command_line_setup_print_and_wrong_names() {
    let m = Machine::new(if cfg!(target_os = "macos") { "darwin" } else { "linux" }, &["codex"]).folder(".cursor");
    let matches = |text: &str, pattern: &str| assert!(regex::Regex::new(pattern).unwrap().is_match(text), "/{pattern}/ is not in:\n{text}");
    let before = m.all();
    let look = command(&m, &[]);
    let print = command(&m, &["--print", "--npx", "codex", "claude-desktop"]);
    let odd = command(&m, &["netscape"]);
    assert_eq!((look.0, print.0, odd.0), (Some(0), Some(0), Some(2)), "{}", look.2);
    matches(&look.2, r"(?s)Codex +runs codex mcp add pacenote -- .*Nothing was changed\. Add --yes to do it\.");
    let codex = r"^Codex\n  codex mcp add pacenote -- npx -y pacenote mcp\n  Then put this line below \[mcp_servers\.pacenote\] in ~/\.codex/config\.toml, [^\n]*\n    tool_timeout_sec = 600\n\nClaude Desktop\n";
    matches(&print.1, codex);
    matches(&odd.2, r#""netscape" is not one of the programs"#);
    assert_eq!((m.all(), m.calls()), (before, vec![]));
    let done = command(&m, &["--yes"]);
    assert_eq!(done.0, Some(0));
    matches(
        &done.2,
        r"(?s)Connected with Pacenote: .*\n\nIts browser comes now, .*\nDownload failed: .*\. Otherwise it comes with the first question\.\n$",
    );
    let entry = &m.json(".cursor/mcp.json")["mcpServers"]["pacenote"];
    let ours = fs::canonicalize(env!("CARGO_BIN_EXE_pacenote")).unwrap();
    assert_eq!(fs::canonicalize(entry["command"].as_str().unwrap()).unwrap(), ours);
    assert_eq!(entry["args"], json!(["mcp"]));
    assert_eq!(command(&m, &["--remove", "--yes", "cursor"]).0, Some(0));
    assert_eq!((m.json(".cursor/mcp.json"), m.calls().len()), (json!({ "mcpServers": {} }), 2));
}
