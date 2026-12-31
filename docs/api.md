# Functions, options and commands

Everything that Pacenote offers, checked against the code of version 2.0.2. How the parts work together is in [architecture.md](architecture.md).

- [Command line](#command-line)
- [Environment variables](#environment-variables)
- [Files on your computer](#files-on-your-computer)
- [MCP server](#mcp-server)
- [Commands that the AI can use](#commands-that-the-ai-can-use)
- [Rust](#rust)

## Command line

```bash
pacenote "<task>" --start <address>
```

Put the task in quotes. Without them, a task that begins with a word such as `read` or `notes` would be taken for one of the commands below.

| Command | What it does |
|---|---|
| `pacenote "<task>"` | does a task and prints the answer. `pacenote run "<task>"` is the same |
| `pacenote notes <address> [words]` | shows what an AI would see of a page. No AI is asked |
| `pacenote read <address> "<question>"` | the part of a page that is about a question. No AI is asked |
| `pacenote batch <file>` | many tasks: one per line, lines of JSON such as `{"task": "...", "start": "..."}`, or a JSON list. `-` reads from the standard input |
| `pacenote mcp` | the [MCP server](#mcp-server) |
| `pacenote setup [names]` | connects Pacenote with the AI programs on this computer, see [below](#pacenote-setup) |
| `pacenote routes` | the ways it remembers |
| `pacenote routes <site> [number]` | one way, or all ways of a website, step by step. With `--playwright` as a script |
| `pacenote routes forget <site> [number]` | forgets one way, or all of a website |
| `pacenote login <address>` | opens a Chrome window where you sign in by hand, and keeps the sign-in |
| `pacenote install` | fetches Lightpanda now instead of with the first task |
| `pacenote doctor` | checks the browser and the AI. It asks the AI one short question |

### Options

| Option | Short | What it does | If not set |
|---|---|---|---|
| `--start <address>` | `-s` | where to begin | needed for a task |
| `--browser <name>` | `-b` | `lightpanda` or `chrome` | `lightpanda`, or `chrome` where that does not start |
| `--show` | | shows the window, only with Chrome | off |
| `--model <name>` | `-m` | the AI for normal steps | `claude-haiku-5-5` |
| `--strong <name>` | | the AI for hard moments, or `none` | `claude-opus-5-6` |
| `--only <sites>` | | websites it may visit, with commas between them | all |
| `--secret <name=VAR>` | | a password from an environment variable. `name=VAR@shop.com` ties it to one website, and `mcp` needs that. Can be given several times | none |
| `--yes` | `-y` | may pay, delete, send and upload files without asking. With `setup`: does not ask before it changes something | asks |
| `--schema <file>` | | a JSON schema. The answer is then JSON in this form | text |
| `--report <file>` | `-r` | writes a replay as one HTML file | none |
| `--json` | | prints the whole result as JSON | off |
| `--steps <n>` | | gives up after so many rounds | 40 |
| `--max-cost <dollars>` | | stops asking the AI when this is used up | no limit |
| `--budget <tokens>` | | how long the notes of a page may be | 1000, with `mcp` 700, with `read` 800 |
| `--parallel <n>` | `-p` | how many tasks at once, only for `batch` | 4 |
| `--no-memory` | | does not use or keep any ways | uses them |
| `--no-check` | | leaves out the second look at the result | looks |
| `--no-login` | | does not use a saved sign-in | uses it |
| `--quiet` | `-q` | prints only the answer | off |
| `--playwright` | | only for `routes`: prints a way as a Playwright script | off |
| `--print` | | only for `setup`: changes nothing and shows how to do it by hand | off |
| `--remove` | | only for `setup`: takes Pacenote out again | off |
| `--npx` | | only for `setup`: the programs start Pacenote with `npx`, not from where it is now. Works as soon as Pacenote is on npm | off |
| `--help`, `--version` | `-h`, `-v` | | |

Names for `--model` and `--strong` are a Claude model, or `openai:<model>`, `gemini:<model>`, `openrouter:<model>`, `ollama:<model>` or `custom:<model>`.

`mcp` uses `--browser`, `--model`, `--strong`, `--only`, `--secret`, `--yes`, `--budget`, `--report`, `--no-memory` and `--no-login`.

### What comes out

- The answer goes to the standard output, everything else to the error output. `NO_COLOR` switches colors off.
- Exit code 0: done. 1: not done, or something went wrong. 2: called in a wrong way. 130: ended by a second Ctrl+C. The first Ctrl+C stops the task in an orderly way. `setup` ends with 1 if it found no program or if something failed.
- `batch` prints one line of JSON for each task as soon as it is finished: `{ task, start, ok, answer, why, url, ms, known, cost }`. `why` is only there if something went wrong. The exit code is 0 only if all tasks are done.

If nobody sits at the terminal, or with `batch`, nobody can be asked. Then everything that needs a yes is refused, unless you add `--yes`.

If there is a saved sign-in for the start address, the task begins signed in. It then stays on this website, unless you name others with `--only`.

### `pacenote setup`

Looks for AI programs on this computer, shows what it will do, and asks once. With names it takes only these, for example `pacenote setup codex cursor`.

| Name | Program | What `setup` does |
|---|---|---|
| `claude` | Claude Code | runs `claude mcp add` |
| `codex` | Codex | runs `codex mcp add`, and then gives Pacenote more time in `config.toml` |
| `gemini` | Gemini CLI | runs `gemini mcp add` |
| `opencode` | opencode | runs `opencode mcp add` |
| `cursor` | Cursor | writes an entry into `~/.cursor/mcp.json` |
| `vscode` | VS Code | writes an entry into `~/.copilot/mcp-config.json` |
| `windsurf` | Windsurf, now called Devin Desktop | writes an entry into its `mcp_config.json` |
| `claude-desktop` | Claude Desktop | writes an entry into its `claude_desktop_config.json` |
| `t3` | T3 Code | changes nothing, shows what to enter in its settings |

- **Settings files.** Where `setup` writes an entry, the rest of the file stays as it is, and a copy of the old file is put next to it. If the file has comments or a mistake in it, or if a new entry would lose settings of yours, nothing is changed, and `setup` shows what to do by hand.
- **Codex** stops a tool after 60 seconds, and a whole task can take longer. So `setup` adds the line `tool_timeout_sec = 600`. If Codex cannot read its settings after that, the line is taken out again.
- **Where Pacenote is started from.** The programs start it from where it is now, with full paths. If it came with `npx` or belongs to a project, they start it with `npx -y pacenote mcp`, because it may not stay in that place.
- **Without a terminal** nobody can be asked, so `setup` only tells what it would do. With `--yes` it does it.
- **After that,** close the programs completely and start them again.
- **The browser.** If Lightpanda is missing, `setup` downloads it at the end, so that the first question of your AI does not have to wait for it. With `PACENOTE_ENGINE=chrome` it does not.

We tried it on a Mac on December 31, 2026, with Claude Code 2.1.356, Codex 0.179.0, Gemini CLI 0.59.0 and opencode 1.18.31. The entries for Cursor, VS Code, Windsurf and Claude Desktop follow the documentation of these programs, but we did not try the programs themselves. Windows and Linux were only tried with made-up programs in the tests.

## Environment variables

| Variable | What it is for |
|---|---|
| `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_PROFILE` | the sign-in for the Claude API. Without them and without `ant auth login`, Pacenote uses the `claude` command |
| `OPENAI_API_KEY`, `GEMINI_API_KEY`, `OPENROUTER_API_KEY` | the keys of other providers |
| `OLLAMA_HOST` | the address of Ollama, `http://127.0.0.1:11434` if not set |
| `PACENOTE_BASE_URL`, `PACENOTE_API_KEY` | address and key for `custom:<model>`, any server that speaks the OpenAI format |
| `PACENOTE_FAST_MODEL` | the AI for normal steps, if `--model` is not given |
| `PACENOTE_MODEL` | the AI for hard moments, if `--strong` is not given |
| `PACENOTE_ENGINE` | `lightpanda` or `chrome`, if `--browser` is not given |
| `PACENOTE_BROWSER`, `LIGHTPANDA_EXECUTABLE_PATH` | your own Lightpanda file |
| `CHROME_PATH` | your own Chrome, Chromium or Brave |
| `PACENOTE_HOME` | the folder for ways and sign-ins, `~/.pacenote` if not set |
| `XDG_CACHE_HOME` | the folder for the downloaded browser, `~/.cache` if not set |
| `XDG_CONFIG_HOME` | where the sign-in of `ant auth login` and the settings of some AI programs are looked for, `~/.config` if not set |
| `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `GEMINI_CLI_HOME`, `COPILOT_HOME` | for `setup`: where the settings of Claude Code, Codex, Gemini CLI and VS Code are, if you have moved them |
| `APPDATA` | for `setup` on Windows: the folder with the settings of the programs |
| `NO_COLOR` | no colors in the terminal |

For the tests there is also `TEST_BROWSER` (`lightpanda` or `chrome`).

## Files on your computer

| Place | What is in it |
|---|---|
| `~/.pacenote/sites/<website>.json` | the ways of a website, and which controls were useful there |
| `~/.pacenote/logins/<website>.json` | a saved sign-in: the cookies of this website and its local storage |
| `~/.pacenote/empty/` | an empty folder in which the `claude` command is started, so that it does not read your files |
| `~/.cache/pacenote/lightpanda-<!--=lightpanda-->1.0.11<!--/-->` | the browser |

Files with ways and sign-ins can only be read by you. To remove a sign-in, delete its file.

`pacenote setup` also changes the settings of the AI programs that you connect. The copy of an old settings file lies next to it. Its name has the date in it and ends in `.bak`.

## MCP server

`pacenote mcp` speaks the Model Context Protocol over standard input and output, in the versions 2025-11-25, 2025-06-18, 2025-03-26 and 2024-11-05. The browser starts with the first call, and starts again if it has ended. If it still has to be downloaded, a call waits 40 seconds for it at most. Then the answer says how much has arrived, and the download goes on. After an hour without a call it is closed. The pages are gone then, and the next answer tells the AI to begin again with `open`.

### `browse`

Drives the browser with [commands](#commands-that-the-ai-can-use), one per line.

| Field | Needed? | What it is |
|---|---|---|
| `do` | needed | the commands |
| `task` | with the first call | what the person wants, in their words. The notes then show what matters for it, and the way can be found again |
| `tab` | optional | a name, if several pages are needed at once. Every tab has its own cookies |

Three commands exist only here:

| Command | What it does |
|---|---|
| `look` | shows the notes of the page again |
| `repeat` | walks the way that is remembered for this task |
| `repeat 1 city=Lisbon; guests=2` | walks a way from the list `KNOWN HERE`, with these values |

The answer is text. It can contain:

- what was done, one line for each command
- `KNOWN WAY`: this task was done before, `repeat` walks it
- `KNOWN HERE`: up to three similar tasks that are known on this website
- `PAGE`: the notes of a new page
- `NEW ON THE PAGE`: only what has changed since the last call

### `remember`

Keeps the way of the last task. It is missing with `--no-memory`.

| Field | Needed? | What it is |
|---|---|---|
| `inputs` | needed | the words of the task that can change, such as `{ "city": "Lisbon" }` |
| `question` | needed | true if the task was to find something out |
| `answer` | optional | the answer alone, copied from the page. The next time it is read at the same place |
| `tab` | optional | as above |

### `do_task`

Hands a whole task to the agent of Pacenote and returns the result. It is missing if Pacenote cannot reach an AI.

| Field | Needed? | What it is |
|---|---|---|
| `task` | needed | the task with everything it has to know |
| `start` | needed | the address to begin at |
| `schema` | optional | a JSON schema for the answer |

If something needs a yes from a person, the server asks through your AI program with `elicitation/create`. If the program does not support that, the action is refused, and the AI is told to talk to you.

Two rules are stricter here than on the command line, because an AI writes the task. An upload needs a yes even if the task names the file. And a secret is only typed on the website that was named with it: `pacenote mcp --secret password=VARIABLE@shop.com`.

Progress of `do_task` is reported if the program asks for it, and a task can be cancelled.

## Commands that the AI can use

The same for the agent, for `browse` and for `say::parse()`.

| Command | What it does |
|---|---|
| `click 12` | clicks the control with this number |
| `click "June 14"` | clicks something without a number, by its text |
| `type 13 the text` | replaces what is in the field. `+enter` at the end presses Enter after it |
| `select 14 the option` | chooses from a list |
| `press Escape` | a key or several together, such as `Control+A` |
| `hover 12`, `doubleclick 12` | moves the mouse there, or clicks twice |
| `drag 15 to 16` | pulls one thing onto another |
| `upload 17 /path/file.png` | puts a file into a file field |
| `find <words>` | searches the whole page and shows other notes |
| `read <question>` | gives the text of the page about a question |
| `scroll down`, `scroll up` | |
| `back`, `forward`, `reload`, `wait` | |
| `open https://...` | goes to an address. `open /tea` means a page of the same website |
| `next: <words>` | what the AI expects to need on the page that follows |
| `note: <text>` | something to keep for later pages |
| `done <answer>`, `fail <why>`, `ask <question>` | the end, or a question to the person. Only for the agent |

## Rust

Pacenote is a crate for [tokio](https://tokio.rs) and needs Rust 1.95 or newer:

```bash
cargo add pacenote --git https://github.com/Danadev25L/pacenote
cargo add tokio --features macros,rt-multi-thread
```

```rust
use pacenote::agent::{Options, run};

#[tokio::main]
async fn main() -> pacenote::Result<()> {
    let start = "https://books.toscrape.com".into();
    let options = Options { start, ..Options::default() };
    let done = run("What is the cheapest travel book?", options).await?;
    println!("{}", done.answer);
    Ok(())
}
```

Every part is a module of its own, such as `pacenote::agent`. The headings below name them. The types that all parts share are at the top: `Cmd`, `Error`, `Node`, `Result`, `Snap`, `Spent`, `Verb`, `Where`. This page shows what most programs need, `cargo doc --open` shows everything.

- What talks to a browser or to an AI is `async`.
- `Browser`, `Page` and `Trails` are handles. A clone is the same browser, page or memory.
- An `Error` is a sentence for a person. Its field `last` says that trying again would not help.
- What you hand over as a function is a closure in an `Arc`. If it has something to wait for, it returns a boxed future: `Arc::new(|question| Box::pin(async move { … }))`.
- Data without a fixed form, such as a schema or a saved sign-in, is a `serde_json::Value`.

### `agent`

`run(task, options)` does one task and returns [what came of it](#finished). `Agent::new(options)` keeps the options, and `agent.run(task)` can be called many times.

#### `Options`

| Field | Type | What it does |
|---|---|---|
| `start` | `String` | address to begin at. If it is empty, the task begins on the page that is open |
| `engine` | `Option<Engine>` | which browser to start |
| `browser` | `Option<Browser>` | uses this browser and leaves it open. Otherwise every run starts one and closes it |
| `page` | `Option<Page>` | uses a page that is already open |
| `state` | `Option<Value>` | a saved sign-in, from `page.save_state()` or `load_login()` |
| `ai` | `Option<Arc<dyn Ai>>` | the AI for normal steps, see [`ai`](#ai) |
| `strong` | `Strong` | the AI for hard moments: `Usual`, `Off` or `Given(ai)` |
| `budget` | `Option<f64>` | tokens per page, 1000 if not set |
| `max_steps` | `Option<u32>` | rounds with the AI, 40 if not set |
| `max_cost` | `Option<f64>` | in dollars |
| `only` | `Vec<String>` | websites it may visit, all if empty |
| `secrets` | `Vec<Secret>` | `Secret { name, value, site }`. If `site` is `None`, it may only be typed on the website where the task started |
| `allow` | `Allow` | paying, deleting, sending, and uploading files that the task does not name: `Ask` if not set, `All` or `None` |
| `confirm` | `Option<AskPerson>` | is asked before a risky action, with `Question { what, why, url }`. Without it, `Allow::Ask` means no |
| `answer` | `Option<Reply>` | answers a question of the AI to the person |
| `schema` | `Option<Value>` | a JSON schema for the answer |
| `trails` | `Memory` | the memory: `Usual`, `Off` or `Given(trails)` |
| `unchecked` | `bool` | `true` leaves out the second look |
| `view` | `Option<View>` | shows the AI something else than the notes |
| `system` | `Option<String>` | replaces the instructions for the AI. Needed together with `view` |
| `on` | `Option<On>` | hears about the [progress](#event) |
| `signal` | `Option<CancellationToken>` | stops the task. The type comes from `tokio-util` |
| `goal` | `Option<String>` | the words of the person, if the task is not in their own words. Only files that are named there may be uploaded without a question |

#### `Finished`

| Field | What it is |
|---|---|
| `ok` | is the task done? |
| `answer` | the answer as text |
| `data` | the answer in the form of `schema` |
| `why` | what went wrong, if `ok` is false |
| `question` | what the AI needs to know from a person, if it stopped for that |
| `sure` | did the second look agree? `None` if there was none |
| `url` | where it ended |
| `turns`, `actions` | how often the AI was asked for the next step, and how many actions there were |
| `spent` | `Spent { calls, input, output, cost }`: all AI calls, tokens read and written, dollars |
| `ms` | how long it took |
| `known` | was the way known from before? |
| `route` | the way that was learned, if there is one |
| `trace` | everything that happened, for `trace::report()` |
| `acts`, `told` | what was done, for the machine and in words |

A task that fails is no error, it is a `Finished` with `ok: false`. An error means that no other task could be done either: there is no AI, or no browser.

#### `Event`

| `session::Event` | Fields |
|---|---|
| `Open` | `url` |
| `Think` | `turn`, `model`, `tokens`, `text`: what the AI wants to do |
| `Act` | `ok`, `idle`, `text`: what was done. `idle` means that nothing happened |
| `Info` | `text`, for example that a way is known |
| `End` | `ok`, `answer`, `why` |

### `batch`

`batch(&jobs, many)` does many tasks in one browser and returns a `Vec<Finished>` in the order of the jobs. The first task of each kind goes ahead and learns the way, the others follow on it.

A `Job` is `{ task, o }`, and `o` are the `Options` of this task. `Many` is what all tasks have in common: `parallel` (4 if not set), `browser`, `engine`, `trails`, and `done`, a function that is called after each task with its place in the list and its result.

### `engine`

| Function | What it does |
|---|---|
| `Browser::launch(Launch { browser, path, install, patience, args, say, show, pages })` | starts Lightpanda or Chrome. If `browser` is `None` it is Lightpanda, or Chrome where Lightpanda does not start. `install: false` forbids the download. `patience` says how long to wait for it: after that the start fails, but the download goes on for the next one. `pages` says how many pages may be open at once, 64 with Lightpanda if not set |
| `Browser::connect(url, kind)` | uses a browser that is already running, by its WebSocket address |
| `browser.new_page(Open { state, before, after, plain, gate, sealed, agent })` | opens a page with cookies of its own. `plain: true` reads it the way other AI agents see it, without any guesses. `before` and `after` are scripts for every page, run before and after the reader. `gate` and `sealed` say [what may leave the page](#what-may-leave-a-page) |
| `browser.close()` | ends the browser |
| `browser.gone()` | true if a browser that was started here has ended |
| `find_chrome()`, `find_lightpanda()` | the path of the browser, if there is one |
| `has_lightpanda()` | is there a Lightpanda for this kind of computer? For Windows there is none |
| `install_lightpanda(say)` | downloads Lightpanda, checks it, and returns its path. If the line breaks off or the program is stopped, the next call goes on from there |
| `LIGHTPANDA_VERSION` | `"<!--=lightpanda-->1.0.11<!--/-->"` |

| `Page` | What it does |
|---|---|
| `goto(url)`, `goto_within(url, ms)` | opens an address and waits until the page has come to rest, 20 seconds at most if nothing else is said. `shop.com` is enough for `https://shop.com`. Returns `Where { url, title, status, wall }`. `wall` names a check that wants to know if you are human |
| `here()` | the same four facts about the page that is open |
| `index()` | reads the page: the [snapshot](architecture.md#snapshot) that `notes`, `passages` and `outline` need. With `plain` it also has `lines`, the page as text in the form of Playwright's snapshots |
| `settle(Settle { timeout, idle, load })` | waits until the page has come to rest. `false` if it did not |
| `history(step)` | `-1` goes back, `1` goes forward |
| `eval(code)`, `eval_with(function, args)` | runs JavaScript in the page and returns plain data. `args` is a list: `json!([1, 2])` |
| `point_at(x, y)`, `click_at(x, y)`, `click_with(x, y, Press { double, right })`, `drag(from, to)`, `wheel(x, y, down)` | the mouse |
| `press(keys)`, `insert(text)`, `type_slow(text)` | the keyboard |
| `set_files(number, paths)` | files for a file field, by its number in the snapshot |
| `screenshot()` | a PNG picture. Only useful in Chrome, because Lightpanda draws nothing |
| `save_state()`, `load_state(state)` | cookies and local storage |
| `status()`, `header(name)`, `requests()`, `errors()`, `visited()` | what the page has done so far: its HTTP status and headers, the last 200 requests and 50 errors of its scripts, all addresses it was on |
| `send(method, params)` | any message of the Chrome DevTools Protocol |
| `halt(why)` | ends everything that waits for this page. `halt("")` lets it go on |
| `close()`, `closed()` | a page is also closed when its last handle is dropped. A page with a gate is emptied first, so that nothing leaves in its last moment. This takes about a tenth of a second, and never more than 5 seconds |

These functions of `Page` do not ask the guard. For an agent of your own, use a `Session`.

#### What may leave a page

A `gate` is asked about every request before it leaves your computer, also about each step of a redirect. It gets `Asks { method, url, headers, body, kind, main }` and returns a `Word`: `Go`, `Stop`, or `Answer { status, headers, body }`, which the page then gets instead of a real answer.

In Chrome some things go around the gate, for example sockets. A page with `sealed: true` does not have them: it opens no sockets and no windows, and no files arrive. In Lightpanda such a page has no frames either.

In two cases something can still leave without asking the gate:

- **You press with the mouse at a point yourself,** with `click_at`, `click_with` or `drag`. If a link or a form with `target="_blank"` lies there, in a closed shadow root that stands in the HTML of the page (`shadowrootmode="closed"`), it opens a window without a gate. A `Session` presses the thing itself, so with a `Session` this does not happen.
- **You use a Chrome that somebody else has started,** with `Browser::connect`. It sends reports about a page if the website asks for them with the header `Reporting-Endpoints`, and it loads a page ahead if a `<link rel="prerender">` names one. The Chrome that Pacenote starts does neither.

### `session` and `guard`

A session is one visit to a website, without an AI. It reads, acts, asks the guard and remembers. This is a whole loop:

```rust
use std::sync::Arc;

use pacenote::engine::{Browser, Launch, Open};
use pacenote::guard::{Allow, Guard, Rules};
use pacenote::notes::BUDGET;
use pacenote::say::parse;
use pacenote::session::{Session, Visit};
use pacenote::trail::Trails;

#[tokio::main]
async fn main() -> pacenote::Result<()> {
    let start = "https://books.toscrape.com";
    let goal = "What is the cheapest travel book?";
    let browser = Browser::launch(Launch::default()).await?;
    let page = browser.new_page(Open::default()).await?;
    page.goto(start).await?;

    let rules = Rules {
        start: start.into(),
        goal: goal.into(),
        allow: Allow::None,
        ..Rules::default()
    };
    let mut session = Session::new(page, Visit {
        goal: goal.into(),
        guard: Arc::new(Guard::new(rules)),
        trails: Some(Trails::default()),
        ..Visit::default()
    });
    session.see().await?;

    let view = session.view(BUDGET);
    let answer = "click \"Travel\""; // here you ask your AI, with view.text
    for command in &parse(answer).cmds {
        let done = session.act(command, Some(&view)).await?;
        println!("{}", done.say); // clicked "Travel"
    }

    println!("{}", session.url()); // …/travel_2/index.html
    browser.close().await;
    Ok(())
}
```

| `Session` | What it does |
|---|---|
| `Session::new(page, Visit { goal, start, guard, trails, on })` | begins a visit. Without `trails` it remembers nothing |
| `see()` | reads the page again |
| `view(budget)` | the notes: `Notes { text, whole, shown, tokens, controls, seen, left, chance }` |
| `act(&command, Some(&view))` | carries out one command, after the guard has said yes. The `Outcome` says whether it worked (`ok`), what happened in one sentence (`say`), why not (`why`), whether nothing changed (`idle`), whether another page is open (`moved`), what is new (`fresh`), and for `read` the text (`text`) |
| `text(question, budget, labels)` | the texts of the page about a question. `labels` are words that probably stand next to the answer, or nothing |
| `title()`, `url()` | with secrets taken out |
| `recall(ask)` | is there a way for this task? If so, the field `way` is set. Otherwise it returns a hint about a similar task, or an empty text. `ask` can be an AI for tasks that are only phrased differently |
| `walk()` | walks the known way until its end (`None`) or until an AI is needed (`Halt { why, order }`) |
| `answer()` | after `walk()`: reads the answer where it stood last time. Trust it only if `sure` is true |
| `learn(Some(&Lesson { inputs, .. }), Some(&Gist { answer, .. }))` | remembers the way. `inputs` is a list of `Var { name, value }` |
| `trace` | the diary, for `trace::report()` |

To learn a way, set the field `start_url` to the address where it began.

| `guard` | What it does |
|---|---|
| `Guard::new(Rules { allow, ask, only, secrets, start, goal, how })` | the rules for one task. They mean the same as in [`Options`](#options-1), `ask` is `confirm`. `goal` is the task: files that it names may be uploaded without a question. `how` is added to a refusal if nobody can be asked, and says what to do then |
| `address(url)` | `None` if this address is allowed, or the reason why not |
| `check(&command, aim, &place)` | the same for one command |
| `fill(text)`, `hide(text)` | puts the real secrets in, or takes them out |
| `mask(&mut snapshot)` | takes secrets out of a snapshot and marks texts that give orders |
| `is_private(host)` | a function of its own: is this `localhost` or an address of a private network? |

### `notes`, `read`, `outline` and `say`

| Function | What it does |
|---|---|
| `notes::notes(&snapshot, &Ask { goal, look, history, known, budget, .. })` | the notes of a page. `look` are words that are needed now, on top of the goal. Returns `Notes`, as `view` does |
| `notes::BUDGET` | `1000.0`, the length of the notes in tokens if nothing else is said |
| `read::passages(&snapshot, question, budget, labels)` | the texts of a page that are about a question |
| `outline::outline(&snapshot)` | which heading, row and part of the page every entry belongs to |
| `say::parse(answer)` | reads the commands in an answer: `Plan { cmds, next, note }` |
| `say::tell(&command, name)` | the other way round: a command as a short sentence |
| `say::RULES` | the commands, as the AI is told about them |

### `trail`, `login` and `export`

| Function | What it does |
|---|---|
| `Trails::default()`, `Trails::new(&folder)` | the memory in the folder of Pacenote, or in one of your own |
| `trails.hosts()` | all websites it knows |
| `trails.site(host)` | what is known about a website: `Site { host, routes, used, .. }`. `trail::place(url)` gives you the `host` |
| `trails.matches(host, task)` | the way whose words fit the task, if there is one |
| `trails.near(host, task)` | similar ways, the most similar first |
| `trails.forget(host, &route)`, `trails.save(host)` | takes a way out, and writes the file |
| `trail::home()` | the folder of Pacenote |
| `export::as_playwright(&route, origin)` | a way as the source text of a Playwright script |
| `login::load_login(url)`, `login::save_login(url, &state)` | saved sign-ins |

### `ai`

| Function | What it does |
|---|---|
| `make_ai(name, AiOptions { effort, via, patience })` | an AI by its name, the same names as for `--model`. `effort` says how much Claude thinks before it answers, `"low"` if not set. `via` is `Via::Sdk` or `Via::Cli`. `patience` is the longest wait for one answer in milliseconds, 180,000 if not set |
| `usable(name)` | can this AI be asked without further set-up? |
| `has_ai()` | the same for the AI of the normal steps |
| `fast()`, `strong()` | the names of the two AIs |
| `read_json(text)` | the JSON in an answer that may have words around it |

Your own AI is anything with the trait `Ai`. This one passes every question on, and tells how long it was:

```rust
use std::sync::Arc;

use futures_util::future::BoxFuture;
use pacenote::ai::{Ai, Answer, Question};

struct Watched(Arc<dyn Ai>);

impl Ai for Watched {
    fn model(&self) -> &str {
        self.0.model()
    }
    fn ask(&self, q: Question) -> BoxFuture<'_, pacenote::Result<Answer>> {
        println!("{} is asked {} letters", self.model(), q.text.len());
        self.0.ask(q)
    }
}
```

An `Answer` needs its `text`, and for a question with a `schema` also `json`. The token numbers and `cost` are only used for counting.

### `trace`, `mcp`, `protocol` and `setup`

| Function | What it does |
|---|---|
| `trace::report(&traces, title)` | the replay as an HTML page, for one trace or for several |
| `mcp::serve(options)` | the MCP server, on the standard input and output |
| `mcp::Server::new(options, peer)` | the same without a connection, for `Protocol` or `talk` |
| `protocol::talk(make, input, output)` | connects an MCP server of your own with the program that has started it, until that program hangs up. `make` gets the `Peer` and returns your `Tools` in an `Arc` |
| `setup::connect(Connect { .. })` | what `pacenote setup` does, for any MCP server. Returns `Connected { ok, programs }`, with `Program { id, title, state, why, copy }` for each program that was found |

The options of `mcp` are `engine`, `browser`, `budget`, `trails`, `only`, `secrets`, `yes`, `ai`, `strong`, `report`, `state`, `say` and `idle`. `state` is a function that returns the saved sign-in for an address. `say` gets news about the browser, such as its download. `idle` says after how long without a call the browser is closed, one hour if not set. The others mean the same as in [`Options`](#options-1) and on the command line.

An MCP server of your own, without anything about browsers, is anything with the trait `protocol::Tools`:

| `Tools` | What it does |
|---|---|
| `about()` | `About { name, title, version, instructions }` |
| `tools()` | your tools, each as JSON with `name`, `title`, `description`, `inputSchema` and `annotations` |
| `call(name, args, call)` | does the work of a tool and returns `Reply::good(text)` or `Reply::bad(text)`. `call.say` reports how far it is, `call.signal` tells when the other program does not want the result any more |
| `close()` | the other program has hung up. You can leave it out |

`Peer` is the program on the other side. `peer.ask(message, schema, &signal, limit)` shows a question to the person there and returns the answer as JSON with `action` and `content`. It only works if `peer.can_ask()` is true.

`Connect` has these fields:

| Field | What it is |
|---|---|
| `name`, `title` | the name of the entry and of the package on npm, and the name for people |
| `bin`, `args` | the program that starts the server, the one that is running if not set, and what comes after it, `mcp` if empty |
| `only`, `remove`, `print`, `yes`, `npx` | the same as on the command line. `only` is a list of names |
| `say`, `ask` | where the messages go, and how the person is asked. Without `ask` and `yes` nothing is changed |
| `example` | a sentence to try, shown at the end |
| `browser` | downloads Lightpanda as well if it is missing |
| `platform`, `home`, `env` | another computer, for tests |
