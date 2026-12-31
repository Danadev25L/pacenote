# Why Pacenote is built this way

Each part tells one decision: what was decided, why, what it costs, and when it would be time to think again. How the parts work is in [architecture.md](architecture.md).

The numbers were measured by us unless another source is named, and with version 1 unless something else is said. Version 2 writes the same notes, so they still hold: [part 9](#9-one-program-in-rust) says how we checked that. "The exam" means recorded steps of real people from [Mind2Web](https://huggingface.co/datasets/osunlp/Mind2Web): <!--=exam.steps-->402<!--/--> steps on <!--=exam.sites-->24<!--/--> websites that were kept away until the end, answered by <!--=exam.model-->Claude Haiku 5.5<!--/-->. A step counts as right only if it is the same step the person took, so about half is a normal result. [bench/README.md](https://github.com/Danadev25L/pacenote/tree/v1.0.0/bench) shows how to repeat it.

| | Decision | Main reason |
|---|---|---|
| 1 | [Notes instead of whole pages](#1-notes-instead-of-whole-pages) | as often right, <!--=times(best.tokens, exam.notes.tokens)-->9<!--/--> times less to read |
| 2 | [Notes first, search second](#2-notes-first-search-second) | search alone was right in <!--=pct(exam.search.right, exam.steps)-->21.9<!--/--> % of the steps, notes in <!--=pct(exam.notes.right, exam.steps)-->50.2<!--/--> % |
| 3 | [A small linear model picks, not an AI](#3-a-small-linear-model-picks-not-an-ai) | about <!--=speed.notes[1]-->30<!--/--> ms for a page, no cost, can be explained |
| 4 | [Ways are remembered](#4-ways-are-remembered) | the second time <!--=live.second.seconds-->3.6<!--/--> s instead of <!--=live.first.seconds-->15<!--/--> s |
| 5 | [Lightpanda instead of Chrome](#5-lightpanda-instead-of-chrome) | 50 empty pages open in <!--=speed.pages.lightpanda[1]-->25<!--/--> ms instead of <!--=seconds(speed.pages.chrome[1])-->2.5<!--/--> s |
| 6 | [An own MCP server](#6-an-own-mcp-server) | the notes go to the AI once, after that only what is new |
| 7 | [A small AI first, a strong one when stuck](#7-a-small-ai-first-a-strong-one-when-stuck) | most steps are easy, and the strong AI costs <!--=times(strong.in, small.in)-->40<!--/--> times as much |
| 8 | [Commands as lines, not as JSON](#8-commands-as-lines-not-as-json) | fewer tokens, and small AI models get them right |
| 9 | [One program in Rust](#9-one-program-in-rust) | nothing else has to be installed, and it needs little memory while it waits |

## 1. Notes instead of whole pages

**Decision.** The AI does not get the page. It gets about 1,000 tokens of notes: what can be used and read on the page and matters for the task.

**Why.** In the exam, three ways to show a page were compared with the same AI:

| What the AI gets | Right | Tokens to read | Dollars for 1,000 steps |
|---|---|---|---|
| Notes | <!--=pct(exam.notes.right, exam.steps)-->50.2<!--/--> % | <!--=exam.notes.tokens-->1,666<!--/--> | <!--=usd(exam.notes.cost)-->0.24<!--/--> |
| The full page, answers with a number | <!--=pct(exam.page.right, exam.steps)-->45.8<!--/--> % | <!--=exam.page.tokens-->14,481<!--/--> | <!--=usd(exam.page.cost)-->1.48<!--/--> |
| The full page, may also quote text | <!--=pct(exam.quote.right, exam.steps)-->48.0<!--/--> % | <!--=exam.quote.tokens-->14,480<!--/--> | <!--=usd(exam.quote.cost)-->1.50<!--/--> |

The difference in right answers is too small to mean anything: <!--=range(against)-->+2.2 points, 95 % range −4.0 to 8.6<!--/-->, against the better of the two full pages. So the notes are not more accurate. They are as accurate, and the AI has much less to read.

**What it costs.** Something can be missing in the notes. In the exam, the control that the person used was in the first notes in <!--=exam.inFirstNotes-->97.3<!--/--> % of the steps. For the rest the AI has `find`, which needs another round.

**Think again when** AI models read long pages for almost nothing, or when a new model gets clearly more steps right with the full page than with the notes.

## 2. Notes first, search second

**Decision.** The AI sees notes at once. Searching the page with `find` is the second step, for what is missing.

**Why.** The idea of asking a page with a small query instead of sending all of it comes from the student poster "Adaptive Web Navigation Optimization for Autonomous AI Agents" (ax-query). It needs very little: the authors report about 49 tokens for a query, against 3,369 for a snapshot. In their own test the first click was right in 82.5 % with the snapshot and in 70 to 77.5 % with the search.

We built this idea ourselves and gave it to the same exam. It is our version, not the program of the authors:

| What the AI gets | Right | Tokens to read | Seconds |
|---|---|---|---|
| Notes, and `find` if needed | <!--=pct(exam.notes.right, exam.steps)-->50.2<!--/--> % | <!--=exam.notes.tokens-->1,666<!--/--> | <!--=exam.notes.seconds-->2.8<!--/--> |
| Only search | <!--=pct(exam.search.right, exam.steps)-->21.9<!--/--> % | <!--=exam.search.tokens-->1,839<!--/--> | <!--=exam.search.seconds-->6.5<!--/--> |

Somebody who cannot see a page does not know which words are on it. The search then takes several rounds, and this eats up what it saves.

**What it costs.** Every step sends notes, also when a single word would have been enough.

**Think again when** the way through a website is mostly known in words but not as a remembered way.

## 3. A small linear model picks, not an AI

**Decision.** Which controls go into the notes is decided by a linear model with <!--=weights-->59<!--/--> weights. It runs on your computer.

**Why.**

- **It is fast and free.** Writing the notes for a page took <!--=span(speed.notes)-->21 to 30<!--/--> ms on our computer. Asking an AI to shorten the page would cost another call for each step, and the AI would have to read the whole page for it, which is just what we want to avoid.
- **It can be explained.** Every weight has a name. If a control is missing in the notes, you can add up by hand why. The picture in [architecture.md](architecture.md#from-a-page-to-its-notes) does that for one link.
- **It is small.** The weights are a short list in `src/model.rs`. There is no file to download, no other library, and it works the same on every computer.
- **It is good enough.** With 1,000 tokens, the control that the person used is in the notes in <!--=cover[1000]-->95.1<!--/--> % of <!--=cover.steps-->671<!--/--> steps on the websites of the exam.

**What it costs.** The model compares words. It knows that "basket" and "cart" are the same because a list says so (`words.rs`), not because it understands them. The lists are mostly English.

**Think again when** the right control is missing more often on websites in other languages. The first step would then be longer word lists, the second a small language model for word meanings.

## 4. Ways are remembered

**Decision.** What went well is saved as a way with blanks. The next time it is walked without an AI, and the AI is asked only where it is needed.

**Why.** Many tasks come again with other values. The same <!--=live.tasks-->13<!--/--> tasks on public websites, done twice:

| | Right | Seconds | AI calls | Tokens |
|---|---|---|---|---|
| First time | <!--=live.first.right-->13<!--/--> of <!--=live.tasks-->13<!--/--> | <!--=live.first.seconds-->15<!--/--> | <!--=live.first.calls-->4.8<!--/--> | <!--=live.first.tokens-->12,753<!--/--> |
| Second time | <!--=live.second.right-->13<!--/--> of <!--=live.tasks-->13<!--/--> | <!--=live.second.seconds-->3.6<!--/--> | <!--=live.second.calls-->0.7<!--/--> | <!--=live.second.tokens-->1,868<!--/--> |

The seconds contain the websites and the AI, so they change from run to run. The [README](../README.md#whole-tasks-on-live-websites) says how this one was made.

Three details matter more than the idea itself:

- **A way holds descriptions, not addresses in the page.** A fixed path such as `div:nth-of-type(2) > ul > li` breaks with the next change of the website. Name, role, heading and row together still find the control.
- **A way knows what it does not know.** Choices of that day, such as the cheapest offer, are marked, and the AI is asked again. A recorder would press the old offer.
- **A broken step is healed, not the whole way thrown away.** The AI does the one step, and the way goes on.

**What it costs.** A way can be right in form and wrong in content, for example if a website keeps its buttons but changes what they do. That is why the guard checks known steps too, and why an answer is read from the page of today and never from the memory. The files in `~/.pacenote` also tell which tasks were done on which websites. So on macOS and Linux they are made in such a way that only you can read them.

**Think again when** a remembered way does the wrong thing and nobody notices. One real case of that would be a reason to look at every known way with an AI at the end.

## 5. Lightpanda instead of Chrome

**Decision.** The normal browser is [Lightpanda](https://github.com/lightpanda-io/browser), a browser without a window that is made for programs. Chrome can be chosen with one option.

**Why.** Pacenote needs the page as data, not as a picture, and Lightpanda leaves out everything that is only there for pictures. Measured on one Mac:

- 50 separate, still empty pages are open after <!--=span(speed.pages.lightpanda)-->22 to 25<!--/--> ms. In Chrome this takes <!--=span(speed.pages.chrome)-->2,400 to 2,500<!--/--> ms. How fast a website then loads depends mostly on the network.
- It starts in <!--=span(speed.start)-->51 to 66<!--/--> ms.
- It needs <!--=speed.memory.one-->36.6<!--/--> MB of memory for one page, and <!--=speed.memory.eight-->160<!--/--> MB for eight live websites at the same time.

It is one file of about 90 MB that Pacenote downloads itself. On macOS and Linux nobody has to install a browser.

**What it costs.**

- It is young, and some websites do not work in it. For them there is `--browser chrome`.
- There is none for Windows. Pacenote uses Chrome there.
- It draws nothing, so there are no pictures of the screen.
- A script that never ends closes the connection after about 32 seconds.
- Small things are missing. `js/gaps.js` adds the ones that websites need most.
- It has another license, AGPL-3.0. Pacenote does not contain it. It downloads it from its makers and runs it as a separate program.

**Think again when** a new version breaks more websites than it helps. The code only needs the Chrome DevTools Protocol, so the browser can be changed without touching the rest.

## 6. An own MCP server

**Decision.** Pacenote brings its own MCP server with three tools, written by hand, instead of being a plug-in for the one of Playwright.

**Why.** Everything that a tool returns stays in the context of the AI until the end of the task, and is paid for again with every call. So a server must send little, and it must not send the same thing twice. Pacenote sends the notes of a page once and after that only what is new. The same <!--=mcp.tasks-->13<!--/--> tasks, driven by <!--=mcp.model-->Claude Sonnet 5.6<!--/-->:

| Browser | Right | Tokens read | Dollars for one task |
|---|---|---|---|
| <!--=mcp.other-->Playwright MCP 0.0.88<!--/--> | <!--=mcp.playwright.right-->13<!--/--> of <!--=mcp.tasks-->13<!--/--> | <!--=mcp.playwright.tokens-->34,366<!--/--> | <!--=usd(mcp.playwright.cost, 4)-->0.0304<!--/--> |
| Pacenote, first time | <!--=mcp.first.right-->13<!--/--> of <!--=mcp.tasks-->13<!--/--> | <!--=mcp.first.tokens-->14,519<!--/--> | <!--=usd(mcp.first.cost, 4)-->0.0173<!--/--> |
| Pacenote, second time | <!--=mcp.second.right-->13<!--/--> of <!--=mcp.tasks-->13<!--/--> | <!--=mcp.second.tokens-->6,152<!--/--> | <!--=usd(mcp.second.cost, 4)-->0.0082<!--/--> |

The protocol itself is small: lines of JSON over standard input and output. Pacenote needs seven kinds of messages of it, and they fit into one short file, `protocol.rs`, without another library. This file knows nothing about browsers, so other tools can use it as it is. That real programs understand the server was tried with Claude Code, Codex, Gemini CLI and opencode.

**What it costs.** Changes of the protocol have to be followed by hand. The list of versions is at the top of `protocol.rs`.

**Think again when** the protocol gets something that Pacenote needs and that is hard to build, such as connections over the network with sign-in.

## 7. A small AI first, a strong one when stuck

**Decision.** Claude Haiku 5.5 does the normal steps, with the effort `low`. Claude Opus 5.6 takes over for a few rounds after two failures in a row, when the agent stands on the same page for the 4th time, or when the small AI wants to give up. It works with the effort `medium`. It also does the second look if the first one had doubts.

**Why.** A token costs <!--=times(strong.in, small.in)-->40<!--/--> times as much with the strong AI ($<!--=usd(strong.in)-->4.00<!--/--> instead of $<!--=usd(small.in)-->0.10<!--/--> for a million tokens to read). Most steps are easy once the notes show the right controls. In the <!--=live.tasks-->13<!--/--> live tasks, one task cost $<!--=live.first.cost-->0.0016<!--/--> on average the first time.

**What it costs.** The small AI may walk in a wrong direction for a while before anybody notices. The second look at the end is there for this reason, and it is one more call for each task.

**Think again when** prices or models change. The names can be set with `--model` and `--strong`, so nothing has to be rebuilt.

## 8. Commands as lines, not as JSON

**Decision.** The AI answers with lines such as `type 13 Lisbon +enter`, and `say.rs` reads them.

**Why.** The same command as JSON needs brackets, quotes and field names, and every token that an AI writes costs <!--=times(small.out, small.in)-->5<!--/--> times as much as one it reads. Small AI models also break JSON more easily than a line of text. The reader is forgiving: `13`, `[13]`, `#13`, `e13` and `type Lisbon into 13` all work, and sentences between the commands are ignored.

**What it costs.** A line can be read in more than one way. "Search the shop for shoes." can be a command or a sentence about one. The rules for such cases are in `parse`, and they have to be kept up when AI models change how they write.

**Think again when** the providers offer tool calls that cost no more than text.

JSON is used where the form of the answer matters: for the second look, for the question which words of a task can change, and for `--schema`.

## 9. One program in Rust

**Decision.** Pacenote is one program, written in Rust. Version 1 was written in JavaScript for Node.js. Only what runs inside a website is still JavaScript, because a browser understands nothing else there. These files are in `js/`, and they are built into the program.

**Why.** For version 1, JavaScript was right: there was nothing to build, and an idea could be tried at once. When the design was settled, other things counted more:

- **Nothing else has to be installed.** Version 1 needed Node.js 22. Version 2 is one file.
- **It needs little memory while it waits.** Many AI programs start their MCP servers with every session and keep them running for days. While it waited, version 1 needed <!--=span(speed.waiting.one)-->45.1 to 51.7<!--/--> MB and version 2 needed <!--=span(speed.waiting.two)-->5.9 to 6.5<!--/--> MB (on one Mac, three tries each, without the browser).
- **Mistakes with types are found before the program runs.** In version 1, types were comments, and nothing checked them against the code.
- **Other programs can build on it.** The same code is a library for Rust.

**How we checked that it is still the same.** We gave <!--=same.pages-->2,576<!--/--> recorded pages to both versions and compared everything they made of them. All <!--=same.notes-->10,301<!--/--> notes were the same, letter for letter. The tests of version 1 were carried over, except those for parts that are gone. What version 1 has remembered works in version 2.

**What it costs.**

- There is a build step now. The first build takes a few minutes, and after a change it takes some seconds.
- Each kind of computer needs a program of its own. There are five, and all of them have to be built and tried for every release.
- There are more packages. Version 1 used one library and what Node.js brings along. In Rust, the network, the encryption and the search patterns are packages too, about 150 in all. [THIRD-PARTY.txt](../THIRD-PARTY.txt) names them. For a program that types passwords, fewer would be better.
- Programs in JavaScript cannot import it any more. They can start the command or the MCP server. The notes for a page of Playwright or Puppeteer are only in [version 1](https://github.com/Danadev25L/pacenote/tree/v1.0.0).

**Think again when** many people want to use Pacenote from JavaScript. The first step would be a small package that starts this program, and not a second Pacenote.
