# Contributing

Thank you for wanting to help. This page says how to set up the project, how to test, and what a good change looks like.

Found a security problem? Please do not open an issue or a pull request for it, see [SECURITY.md](SECURITY.md).

## Set up

You need [Rust](https://rustup.rs) 1.95 or newer. Fork the repository on GitHub, clone your fork, and then:

```bash
cargo run -- install     # fetches Lightpanda, about 90 MB, once
cargo test
```

The first build takes a few minutes. After a change, `cargo run -- <arguments>` does the same as `pacenote <arguments>`, for example `cargo run -- notes books.toscrape.com`. A change in `js/` needs a new build too, because these files are put into the program.

## Run the tests

The tests bring their own small websites and play the servers of the AI companies themselves. They need no account and no key, and they cost nothing.

| Command | What it does |
|---|---|
| `cargo test` | all tests, with Lightpanda |
| `TEST_BROWSER=chrome cargo test` | all tests, with Chrome |
| `cargo test --test act` | one file |
| `cargo test --test act guard` | only the tests with this word in their name |
| `cargo fmt --check` | is the code in the usual form? `cargo fmt` puts it into it |
| `cargo clippy --all-targets -- -D warnings` | has the compiler something to complain about? |

| File | What it tests |
|---|---|
| `tests/open.rs` | opening pages, and everything that can go wrong with it |
| `tests/read.rs` | reading pages, comparing rows, reading the commands of an AI |
| `tests/notes.rs` | the notes |
| `tests/act.rs` | clicking, typing, choosing, and the guard |
| `tests/place.rs` | finding an answer again without an AI |
| `tests/agent.rs` | whole tasks, remembered ways, healing |
| `tests/tools.rs` | many tasks at once |
| `tests/mcp.rs` | the MCP server, through its input and output |
| `tests/cli.rs` | the command `pacenote` |
| `tests/setup.rs` | `pacenote setup`, with made-up AI programs in a folder of its own. Your real settings are not touched |
| `tests/ai.rs` | the ways to the AI providers |
| `tests/export.rs` | replay and Playwright export |
| `tests/plain.rs` | the second reader, line by line against what Playwright has written down |
| `tests/seal.rs` | what may leave a page, and what may not |
| `tests/golden.rs`, `tests/golden_memory.rs`, `tests/recorded.rs` | is everything the same as in version 1? They need recorded files that are too big for this repository, so `cargo test` leaves them out |

`tests/site.rs` and `tests/fake.rs` are no tests. They are the small website and the made-up AI that the others use.

## How the code is organised

`src/` has one file for each job, `js/` has what runs inside the website, and `ship/` makes the releases. [docs/architecture.md](docs/architecture.md) shows how the files work together and what each one does. [docs/decisions.md](docs/decisions.md) says why it was built this way, and what would be a reason to change it.

## What a good change looks like

- **It does one thing.** Two ideas are two pull requests.
- **It has a test that fails without it.** If a website trips up Pacenote, build the smallest page that has the same problem and test with that. Tests never open live websites.
- **It helps on websites that nobody has looked at.** No rules for a single website, and no names of websites in the code.
- **It works in Lightpanda and in Chrome.**
- **It brings no new dependency**, unless there is a strong reason. If `Cargo.lock` changes, run `node ship/licenses.mjs`. It writes the licenses of everything that is inside the program into `THIRD-PARTY.txt`.
- **It keeps the words few.** Everything in `src/prompt.rs` and `src/say.rs` is read by the AI again in every step.
- **Its texts are plain.** Short sentences and simple words, in messages, comments and docs. A comment says why, not what.
- **New options and functions are in [docs/api.md](docs/api.md).** `node docs/make.mjs text` tells you if an option is missing.

## Measure before you claim

A change to the reader, the notes or the instructions for the AI can help on one page and do harm on a hundred others. So measure before and after.

The scripts that measured the numbers in the README are part of [version 1](https://github.com/Danadev25L/pacenote/tree/v1.0.0/bench), and they only work with version 1. The numbers about the notes hold for version 2, because it writes the same notes. Version 2 has no scripts of its own for this yet. If you want to change the notes, please open an issue first, so that we can talk about how to measure it.

For whole tasks there is `pacenote batch`. It prints one line for each task, with the answer, the time and the cost. So you can run the same tasks before and after a change:

```bash
cargo run --release -- batch tasks.txt --start books.toscrape.com --no-memory
```

**The rule of the exam.** The recorded websites are split into three parts. Learn from `tune`. Compare ideas on `check`. Never improve anything with `final`: do not train on it, do not look at its mistakes, and do not choose between two versions by its result. It is only there to report how good the finished thing is. As soon as one number has been tuned on it, all of them are worth nothing.

In the pull request, write what you measured, how often, with which AI, and the result before and after.

## The docs

The pictures, the numbers in `docs/` and the PDF are made by one script. After a new measurement, change `docs/numbers.json` and run:

```bash
node docs/make.mjs          # everything
node docs/make.mjs img      # only the pictures
node docs/make.mjs text     # only the texts: puts in the numbers, checks links and names
node docs/make.mjs pdf      # only the PDF
```

Only this script and those in `ship/` need Node.js (22 or newer). This one needs Chrome too. The first time it loads [Mermaid](https://mermaid.js.org), which draws the flow charts, from the npm registry.

## License

Your change gets the license of the project, [MIT](LICENSE).
