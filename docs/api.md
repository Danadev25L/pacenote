# Functions, options and commands

Everything that Pacenote offers, checked against the code of version 1.0.0. How the parts work together is in [architecture.md](architecture.md).

- [Command line](#command-line)
- [Environment variables](#environment-variables)
- [Files on your computer](#files-on-your-computer)
- [MCP server](#mcp-server)
- [Commands that the AI can use](#commands-that-the-ai-can-use)
- [JavaScript](#javascript)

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
| `pacenote doctor` | checks Node.js, the browser and the AI. It asks the AI one short question |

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
| `--npx` | | only for `setup`: the programs start Pacenote with `npx`, not from where it is now | off |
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

We tried it on a Mac on December 31, 2026, with Claude Code 2.1.356, Codex 0.179.0, Gemini CLI 0.59.0, and opencode 1.18.31 and 1.19.6. The entries for Cursor, VS Code, Windsurf and Claude Desktop follow the documentation of these programs, but we did not try the programs themselves. Windows and Linux were only tried with made-up programs in the tests.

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

For tests: `TEST_BROWSER` (`lightpanda` or `chrome`). For the measurements: `PACENOTE_BENCH_DATA` (their folder) and `MIND2WEB` (where the recorded tasks are fetched from).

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

`pacenote mcp` speaks the Model Context Protocol over standard input and output, in the versions 2025-11-25, 2025-06-18, 2025-03-26 and 2024-11-05. The browser starts with the first call, and starts again if it has ended. After an hour without a call it is closed. The pages are gone then, and the next answer tells the AI to begin again with `open`.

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

The same for the agent, for `browse` and for `parse()`.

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

## JavaScript

```js
import { run } from 'pacenote'
```

Pacenote is an ES module for Node.js 22 or newer. Types are included.

### `run(task, options?)` and `Agent`

`run` does one task and returns a [result](#result). `new Agent(options)` keeps the options, and `agent.run(task)` can be called many times, also at the same time.

#### Options

| Option | Type | What it does |
|---|---|---|
| `start` | string | address to begin at |
| `engine` | `'lightpanda'`, `'chrome'` | which browser to start |
| `browser` | `Browser` | uses this browser and leaves it open. Otherwise every run starts one and closes it |
| `page` | `Page` | uses a page that is already open |
| `state` | object | a saved sign-in, from `page.saveState()` or `loadLogin()` |
| `ai` | string or object | the AI for normal steps: a name, or the result of `makeAI()` |
| `strong` | string, object or `false` | the AI for hard moments |
| `budget` | number | tokens per page, 1000 if not set |
| `maxSteps` | number | rounds with the AI, 40 if not set |
| `maxCost` | number | in dollars |
| `only` | string[] | websites it may visit |
| `secrets` | object | `{ password: 'value' }` or `{ password: { value, site } }` |
| `allow` | `'ask'`, `'all'`, `'none'` | paying, deleting, sending, and uploading files that the task does not name. `'ask'` if not set |
| `confirm` | `({ what, why, url }) => Promise<boolean>` | is asked before a risky action. Without it, `'ask'` means no |
| `answer` | `(question) => Promise<string>` | answers a question of the AI to the person |
| `schema` | object | a JSON schema for the answer |
| `trails` | `Trails` or `false` | the memory. `false` switches it off |
| `check` | boolean | `false` leaves out the second look |
| `view` | `(session) => Promise<{ text, whole }>` | shows the AI something else than the notes |
| `system` | string | replaces the instructions for the AI. Needed together with `view` |
| `on` | `(event) => void` | [progress](#events) |
| `signal` | `AbortSignal` | stops the task |

#### Result

| Field | What it is |
|---|---|
| `ok` | is the task done? |
| `answer` | the answer as text |
| `data` | the answer in the form of `schema` |
| `why` | what went wrong, if `ok` is false |
| `question` | what the AI needs to know from a person, if it stopped for that |
| `sure` | did the second look agree? |
| `url` | where it ended |
| `turns`, `actions` | how often the AI was asked for the next step, and how many actions there were |
| `spent` | `{ calls, in, out, cost }`: all AI calls, tokens read and written, dollars |
| `ms` | how long it took |
| `known` | was the way known from before? |
| `route` | the way that was learned, or `null` |
| `trace` | everything that happened, for `report()` |

`run` does not throw if a task fails. It throws if no AI is set up, or if the browser cannot be started.

#### Events

| `type` | Other fields |
|---|---|
| `open` | `url` |
| `think` | `turn`, `model`, `tokens`, `text`: what the AI wants to do |
| `act` | `ok`, `idle`, `text`: what was done. `idle` means that nothing happened |
| `info` | `text`, for example that a way is known |
| `end` | the whole result |

### `batch(jobs, options?)`

Does many tasks in one browser and returns the results in the order of the jobs. A job is `{ task, start }` and can have options of its own. The first task of each kind goes ahead and learns the way, the others follow on it.

It takes the options of `Agent`, and also `parallel` (4 if not set) and `done(result, job)`, which is called after each task.

### `Browser` and `Page`

| Function | What it does |
|---|---|
| `Browser.launch({ browser, path, install, args, say, show, pages })` | starts Lightpanda or Chrome. Without `browser` it is Lightpanda, or Chrome where Lightpanda does not start. `install: false` forbids the download, `pages` says how many pages may be open at once (64 with Lightpanda) |
| `Browser.connect(url, kind?)` | uses a browser that is already running, by its WebSocket address |
| `browser.newPage({ state, plain, before, after })` | opens a page with cookies of its own. `plain: true` reads it the way other AI agents see it, without any guesses. `before` and `after` are lists of scripts for every page, run before and after the reader |
| `browser.close()` | ends the browser |
| `browser.gone` | true if a browser that was started here has ended |
| `findChrome()`, `findLightpanda()` | the path of the browser, or `null` |
| `installLightpanda(say?)` | downloads Lightpanda, checks it, and returns its path |
| `LIGHTPANDA_VERSION` | `'<!--=lightpanda-->1.0.11<!--/-->'` |

| `Page` | What it does |
|---|---|
| `goto(url, { timeout })` | opens an address and waits until the page has come to rest. `shop.com` is enough for `https://shop.com`. Returns `{ url, title, status, wall }`. `wall` names a check that wants to know if you are human |
| `where()` | the same four facts about the page that is open |
| `index()` | reads the page: the [snapshot](architecture.md#snapshot) that `notes`, `passages` and `outline` need. With `plain: true` it also has `lines`, the page as text in the form of Playwright's snapshots |
| `settle({ timeout, idle })` | waits until the page has come to rest. `false` if it did not |
| `history(step)` | `-1` goes back, `1` goes forward |
| `eval(function, ...values)` | runs a function in the page and returns plain data |
| `clickAt(x, y)`, `wheel(x, y, dy)`, `dragTo(from, to)` | the mouse |
| `press(keys)`, `insert(text)`, `typeSlow(text)` | the keyboard |
| `setFiles(number, paths)` | files for a file field, by its number in the snapshot |
| `screenshot()` | a PNG picture. Only useful in Chrome, because Lightpanda draws nothing |
| `saveState()`, `loadState(state)` | cookies and local storage |
| `send(method, params)` | any message of the Chrome DevTools Protocol |
| `halt(why)` | ends everything that waits for this page |
| `close()` | |
| `closed` | true if the page was closed, or if its browser has ended |

These functions of `Page` do not ask the guard. For an agent of your own, use a `Session`.

### `Session` and `Guard`

A session is one visit to a website, without an AI. It reads, acts, asks the guard and remembers. This is a whole loop:

```js
import { Browser, Guard, parse, Session, Trails } from 'pacenote'

const browser = await Browser.launch()
const page = await browser.newPage()
await page.goto('https://books.toscrape.com')

const goal = 'What is the cheapest travel book?'
const guard = new Guard({ start: 'https://books.toscrape.com', allow: 'none' })
const session = new Session(page, { goal, guard, trails: new Trails() })
await session.see()

const view = await session.view({ budget: 1000 })
const answer = 'click "Travel"'        // here you ask your AI, with view.text
for (const command of parse(answer).do) await session.act(command, view)

console.log(session.url())             // …/travel_2/index.html
await browser.close()
```

| `Session` | What it does |
|---|---|
| `see()` | reads the page again |
| `view({ budget })` | the notes: `{ text, whole, tokens, controls, seen, left, shown }` |
| `act(command, view)` | carries out one command, after the guard has said yes. Returns `{ ok, say, why, idle, moved, fresh, text }`: did it work, what happened in one sentence, why not, whether nothing changed, whether another page is open, what is new, and for `read` the text |
| `text(question, budget)` | the texts of the page about a question |
| `title()`, `url()` | with secrets taken out |
| `recall()` | is there a way for this task? Returns `{ way, hint }` |
| `walk()` | walks the known way until its end (`null`) or until an AI is needed (`{ why, order }`) |
| `answer()` | after `walk()`: reads the answer where it stood last time. Trust it only if `sure` is true |
| `learn({ inputs, answer }, { answer })` | remembers the way. `inputs` is a list of `{ name, value }` |
| `trace` | the diary, for `report()` |

To learn a way, set `session.startUrl` to the address where it began.

| `Guard` | What it does |
|---|---|
| `new Guard({ allow, ask, only, secrets, start, goal, how })` | the rules for one task. They mean the same as in the options of `Agent`, `ask` is `confirm`. `goal` is the task: files that it names may be uploaded without a question. `how` is added to a refusal if nobody can be asked, and says what to do then |
| `address(url)` | empty if this address is allowed, or the reason why not |
| `check(command, node, where)` | the same for one command |
| `fill(text)`, `hide(text)` | puts the real secrets in, or takes them out |
| `mask(snapshot)` | takes secrets out of a snapshot and marks texts that give orders |
| `isPrivate(host)` | a function of its own: is this `localhost` or an address of a private network? |

### Notes without the rest

| Function | What it does |
|---|---|
| `notes(snapshot, { goal, look, budget, history, known })` | the notes of a page. `look` are words that are needed now, on top of the goal. Returns `{ text, whole, tokens, controls, seen, left, shown }` |
| `BUDGET` | `1000`, the length of the notes in tokens if nothing else is said |
| `passages(snapshot, question, budget?)` | the texts of a page that are about a question |
| `outline(snapshot)` | which heading, row and part of the page every entry belongs to |
| `notesFor(page, { goal, look, budget })` | the notes for a page of Playwright or Puppeteer |
| `elementAt(page, number)` | the element behind a number in these notes, as a handle of that program |
| `parse(answer)` | reads the commands in an answer: `{ do, next, note }` |
| `tell(command, name?)` | the other way round: a command as a short sentence |

### Memory

| Function | What it does |
|---|---|
| `new Trails(folder?)` | the memory in a folder, `home()` if none is given |
| `trails.site(host)` | what is known about a website: `{ host, routes, used }` |
| `trails.match(site, task)` | the way whose words fit the task, or `null` |
| `trails.near(site, task)` | similar ways, the most similar first |
| `trails.forget(site, route)`, `trails.save(site)` | takes a way out, and writes the file |
| `home()` | the folder of Pacenote |
| `asPlaywright(route, origin)` | a way as the source text of a Playwright script |
| `loadLogin(address)`, `saveLogin(address, state)` | saved sign-ins |

### AI

| Function | What it does |
|---|---|
| `makeAI(name, { effort, via, patience })` | an AI with one function: `ask({ system, text, images, schema, effort, max, signal })` returns `{ text, json, in, out, cached, cost, ms, model }`. `effort` says how much Claude thinks before it answers, `'low'` if not set. `via` is `'sdk'` or `'cli'`, `patience` the longest wait for one answer in milliseconds, 180,000 if not set |
| `usable(name)` | can this AI be asked without further set-up? |
| `hasAI()` | the same for the AI of the normal steps |
| `FAST`, `STRONG` | the names of the two AIs |
| `readJSON(text)` | the JSON in an answer that may have words around it |

Your own AI is any object with such an `ask`. It has to return `text`, and for a question with a `schema` also `json`. The token numbers and `cost` are only used for counting.

### Other

| Function | What it does |
|---|---|
| `report(trace, { title })` | the replay as an HTML page. Takes one trace or a list of them |
| `serve(options, { input, output })` | the MCP server, on the standard input and output if nothing else is given |
| `new Server(options)` | the same without a connection: `receive(message)` takes a message, and `options.send` gets the answers |
| `talk(make, { input, output })` | connects an MCP server of your own with the program that has started it, until that program hangs up. `make(send)` returns the server |
| `connect(options)` | what `pacenote setup` does, for any MCP server that is on npm. Returns `{ ok, programs }`, with `{ id, title, state, why, copy }` for each program that was found |

The options of `serve` and `Server` are `engine`, `browser`, `budget`, `trails`, `only`, `secrets`, `yes`, `ai`, `strong`, `report`, `state`, `say` and `idle`. `state(address)` returns the saved sign-in for an address. `say(text)` gets news about the browser, such as its download. `idle` says after how many milliseconds without a call the browser is closed, one hour if not set. The others mean the same as in the options of `Agent` and on the command line.

`Protocol` is the base for an MCP server of your own, without anything about browsers:

| `Protocol` | What it does |
|---|---|
| `new Protocol(send, { name, title, version, instructions })` | `send(message)` is called with every message for the other program |
| `tools` | your tools, each with `name`, `title`, `description`, `inputSchema` and `annotations` |
| `call(name, args, { signal, say })` | yours to write: does the work of a tool and returns `{ text, bad }`, `bad` if it did not work. `say(text)` reports how far it is |
| `ask(message, schema)` | shows a question to the person and returns `{ action, content }`. Only if `canAsk` is true |
| `receive(message)`, `close()` | takes a message, and ends the server. `talk` calls both |

`connect` takes these options:

| Option | What it is |
|---|---|
| `name`, `title` | the name of the entry and of the package on npm, and the name for people |
| `bin`, `args` | the file that starts the server, and what comes after it, `['mcp']` if not set |
| `only`, `remove`, `print`, `yes`, `npx` | the same as on the command line. `only` is a list of names |
| `say(text)`, `ask(question)` | where the messages go, and how the person is asked. Without `ask` and `yes` nothing is changed |
| `example` | a sentence to try, shown at the end |
