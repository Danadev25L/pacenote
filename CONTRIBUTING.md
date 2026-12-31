# Contributing

Thank you for wanting to help. This page says how to set up the project, how to test, and what a good change looks like.

Found a security problem? Please do not open an issue or a pull request for it, see [SECURITY.md](SECURITY.md).

## Set up

You need Node.js 22 or newer. Fork the repository on GitHub, clone your fork, and then:

```bash
npm install
node bin/pacenote.js install    # fetches Lightpanda, about 90 MB, once
npm test
```

There is no build step. Change a file in `src/` and run `node bin/pacenote.js` to see what it does.

## Run the tests

The tests bring their own small websites and play the servers of the AI companies themselves. They need no account and no key, and they cost nothing.

| Command | What it does |
|---|---|
| `npm test` | all tests, with Lightpanda |
| `TEST_BROWSER=chrome npm test` | all tests, with Chrome |
| `node --test test/act.test.mjs` | one file |
| `node --test --test-name-pattern="dates" test/act.test.mjs` | only the tests with this word in their name |
| `npm run types` | writes the types for TypeScript into `types/` |

| File | What it tests |
|---|---|
| `test/read.test.mjs` | reading pages, finding texts, comparing rows, reading the commands of an AI |
| `test/notes.test.mjs` | the notes |
| `test/act.test.mjs` | clicking, typing, choosing, and the guard |
| `test/place.test.mjs` | finding an answer again without an AI |
| `test/agent.test.mjs` | whole tasks, remembered ways, healing |
| `test/mcp.test.mjs` | the MCP server, with the official client |
| `test/cli.test.mjs` | the command `pacenote` |
| `test/setup.test.mjs` | `pacenote setup`, with made-up AI programs in a folder of its own. Your real settings are not touched |
| `test/ai.test.mjs` | the ways to the AI providers |
| `test/tools.test.mjs` | replay, Playwright export, sign-ins, the notes inside Playwright |
| `test/plain.test.mjs` | the second reader, line by line against Playwright. Needs Chrome |

## How the code is organised

`src/` has one file for each job. [docs/architecture.md](docs/architecture.md) shows how the files work together and what each one does. [docs/decisions.md](docs/decisions.md) says why it was built this way, and what would be a reason to change it.

## What a good change looks like

- **It does one thing.** Two ideas are two pull requests.
- **It has a test that fails without it.** If a website trips up Pacenote, build the smallest page that has the same problem and test with that. Tests never open live websites.
- **It helps on websites that nobody has looked at.** No rules for a single website, and no names of websites in the code.
- **It works in Lightpanda and in Chrome.**
- **It brings no new dependency**, unless there is a strong reason.
- **It keeps the words few.** Everything in `prompt.js` and `say.js` is read by the AI again in every step.
- **Its texts are plain.** Short sentences and simple words, in messages, comments and docs. A comment says why, not what.
- **New options and functions are in [docs/api.md](docs/api.md).** `node docs/make.mjs text` tells you if one is missing.

## Measure before you claim

A change to the reader, the notes or the instructions for the AI can help on one page and do harm on a hundred others. So measure before and after. This takes seconds and asks no AI:

```bash
node bench/cover.mjs --part check --budgets 500,700,1000
```

[bench/README.md](bench/README.md) shows how to get the recorded tasks and how to run the other measurements.

**The rule of the exam.** The recorded websites are split into three parts. Learn from `tune`. Compare ideas on `check`. Never improve anything with `final`: do not train on it, do not look at its mistakes, and do not choose between two versions by its result. It is only there to report how good the finished thing is. As soon as one number has been tuned on it, all of them are worth nothing.

In the pull request, write how many steps you measured, with which AI, and the result before and after. If the difference is smaller than the range of chance that `bench/report.mjs` prints, say so.

## The docs

The pictures, the numbers in `docs/` and the PDF are made by one script. After a new measurement, change `docs/numbers.json` and run:

```bash
node docs/make.mjs          # everything
node docs/make.mjs img      # only the pictures
node docs/make.mjs text     # only the texts: puts in the numbers, checks links and names
node docs/make.mjs pdf      # only the PDF
```

It needs Chrome. The first time it loads [Mermaid](https://mermaid.js.org), which draws the flow charts, from the npm registry.

## License

Your change gets the license of the project, [MIT](LICENSE).
