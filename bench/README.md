# How to repeat the measurements

The scripts are not in the npm package, so you need the repository:

```bash
git clone https://github.com/Danadev25L/pacenote
cd pacenote
npm install
node bin/pacenote.js doctor     # Node, Lightpanda and an AI ready?
```

Run everything from this folder. Whatever asks an AI costs money or uses up your Claude plan. Our numbers were made through the `claude` command. Your numbers will differ a little, because an AI does not answer the same way every time and websites change.

| Question | Script | AI | Also needed |
|---|---|---|---|
| Does the AI find the right control? | `run.mjs`, `report.mjs` | yes | the recorded tasks, Chrome for the full page |
| Is the right control in the notes? | `cover.mjs` | no | the recorded tasks |
| Does it finish whole tasks on live websites? | `live.mjs` | yes | |
| How does it compare with Playwright MCP? | `mcp.mjs` | yes | Claude Code, Chrome |

## 1. Get the recorded tasks

```bash
node bench/get.mjs        # reads 2 GB, keeps 1 GB
node bench/prepare.mjs    # opens every step in Lightpanda and reads it, no AI
```

To only try the scripts, `node bench/get.mjs 0` takes the first of 11 files. It reads about 205 MB.

These are 325 tasks that people did on 62 websites, from [Mind2Web](https://huggingface.co/datasets/osunlp/Mind2Web) (CC BY 4.0). It is a fixed set, so everybody measures on the same steps. They are stored in `bench/data`, or in the folder that `PACENOTE_BENCH_DATA` names.

The websites are split into three parts:

- `tune`: to learn from
- `check`: to compare ideas
- `final`: 24 websites for the exam. Please do not improve anything with these, or the exam is worth nothing.

## 2. The exam: notes, full page or search

```bash
node bench/run.mjs notes    --part final --steps 400 --name my.notes
node bench/run.mjs snapshot --part final --steps 400 --name my.snapshot
node bench/run.mjs search   --part final --steps 400 --name my.search
node bench/run.mjs snapshot --quote --part final --steps 400 --name my.quote
node bench/report.mjs my.notes my.snapshot my.quote my.search --extra 1056
```

- `notes` is Pacenote. The AI may ask for more with `find`.
- `snapshot` is the full page in the form that Playwright makes for AIs. It needs Chrome. The AI answers with the number of a control. With `--quote` it may also quote the text on it.
- `search` never shows the page. The AI gets the five best matches for each search. This is our own rebuild of the idea on [a poster](../README.md#licenses-and-credit), not the program of its authors.

`--steps 400` gives 402 steps, because tasks are not cut in half. Other options are `--model`, `--effort`, `--workers` and `--budget` (tokens per page). The answers are stored in `bench/data/runs/<name>.jsonl`. **A new run with the same name replaces the old one.**

`report.mjs` compares the first run with each of the others, step by step. `--extra` is the number of tokens that your way to the AI adds to every call. For the `claude` command that was 1,056 on December 31, 2026. Leave it out if you use the API. The dollars are the tokens times the price list. For another AI than Claude Haiku 5.5, name it with `--model`.

To score stored answers again after a change, without an AI:

```bash
node bench/run.mjs notes --part final --steps 400 --again my.notes
```

Three rows of the table in the README come from one run on December 31, 2026. The row "No page, it can only search" is from the day before. The notes were measured three times with small changes to the program in between: 207, 198 and 202 of 402 steps were right.

## 3. Is the right control in the notes?

```bash
node bench/cover.mjs --part final --budgets 500,700,1000
```

This counts how often the control that the person used next is in the notes. It takes seconds and needs no AI.

For `check`, the result is a little too good, because the weights in `src/model.js` were learned from `tune` and `check` together. This way they are learned from `tune` alone:

```bash
node bench/train.mjs --try my-model.json
node bench/cover.mjs --part check --budgets 500,700,1000 --model my-model.json
```

`node bench/train.mjs --save` learns from both parts and writes `src/model.js`.

## 4. Whole tasks on live websites

```bash
node bench/live.mjs --times 2 --parallel 4 --out live.jsonl --report live.html
```

13 tasks on public websites, each done twice. The second time the way is known. The script checks every answer itself. For things that change, such as the newest version of a package, it asks the official source at that moment. You need no account, and nothing is bought or posted. `--only pypi,github` picks single tasks, `--browser chrome` uses Chrome.

## 5. Against Playwright MCP

```bash
npm install --no-save @playwright/mcp
node bench/mcp.mjs --parallel 5 --out mcp.jsonl
```

The same 13 tasks, done by Claude Sonnet 5.6 through the `claude` command. The AI gets nothing but the browser tools and one sentence of instructions. `--arms` picks who takes part:

- `playwright`: the MCP server of Playwright
- `pacenote`: the one of Pacenote, every task twice
- `handover`: the AI may only pass the task on with `do_task`. The cost of the small AI is added.
