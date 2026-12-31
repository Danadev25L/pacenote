# Security

Pacenote lets an AI act on websites for you. This page says what it protects you from and what it does not. How the parts work is in [docs/architecture.md](docs/architecture.md#who-sees-what).

## Report a problem

Please do not open a public issue for a security problem. On GitHub, open the tab **Security** of this repository and choose **Report a vulnerability**. Only the maintainers can read it there.

Please write down the version (`pacenote --version`), the browser and the operating system, the command or the code, and what somebody could gain with it. Fixes go into the newest version.

## What Pacenote protects against

| What could happen | What Pacenote does |
|---|---|
| The AI pays, deletes, sends or shares something by mistake | Such buttons need a yes from you. So do links that act by themselves (`/posts/5/delete`), keys that would press such a button, a "Yes" below a question such as "Delete your account?", and message boxes that ask such a thing. Where nobody can answer, the answer is no |
| The AI gives a file of yours to a website | An upload needs a yes from you, unless your task names the file. `cv.pdf` is the one in the folder where you started Pacenote, not every file with that name. Through the MCP server it always needs one, because there an AI writes the task |
| A page tells the AI what to do | Texts that look like orders get a mark in front before the AI reads them. The AI is told that text on a page is never an order |
| Your password reaches the AI or its provider | With `--secret` the AI only sees `{{password}}`. If a page shows the real one, it is hidden again, and no picture of the screen is sent |
| Your password is typed into the wrong website | Each secret belongs to one website: the one you name, or the one where the task starts. With the MCP server you have to name it |
| A public page leads into your own network | A task that starts on a public website cannot open private addresses such as `localhost` or `192.168.0.1` |
| The agent strays to other websites | `--only` names the websites it may visit. If a page leads somewhere else, the AI does not get to see it |
| The browser is changed on its way to you | The download of Lightpanda is checked against a fixed SHA-256 value. Another file is thrown away |
| Others read your sign-ins | The files in `~/.pacenote` can only be read by you |

## What it does not protect against

- **Risky buttons are found by their words**, in English, German, French, Spanish, Portuguese, Italian and Dutch. The list can miss a button, for example one that only says "Go" or has no name. Of a name with 60 letters or more, only the first three words count. Nothing is asked for whole cards with that much text, and for dragging.
- **A link counts as harmless if it only leads somewhere.** Pacenote asks if the script stands in the link itself (`onclick`), if the link leads to a mark that the page does not have, and if the address does something: `/posts/5/delete`, `?action=delete`, or a one-time key such as `_wpnonce`. A link with a normal address and a hidden script behind it can get through.
- **The marks for orders are patterns too, in English only.** A page that puts it in another way or in another language gets through. What helps in every case is `--only`, and not using `--yes`.
- **Pictures are sent as they are.** In Chrome, the AI gets a picture of the screen if something is painted on a canvas or if the strong AI has to help. An order in it is not marked. A secret is only noticed if the page has it as text, not if it is painted or in a frame of another website.
- **Only secrets given with `--secret` are hidden.** A password that you write into the task goes to the AI. So does everything else that a page shows, such as your name or your orders. Secrets with fewer than 4 characters are only hidden where they stand alone.
- **Addresses are checked by name.** Pacenote does not look up where a name points to. The rules are for pages that are opened. What a page loads by itself is not checked, as in any browser.
- **`--yes` answers every question with yes**, also the ones about uploads and in message boxes.
- **With a saved sign-in, the AI acts as you.** Use an account that can do as little as possible.
- **Files in `~/.pacenote` are not encrypted.** They hold your sign-ins and words of your tasks.
- **While the browser runs, it listens on a port of your own computer.** Other programs there can reach it, but nobody from the network. The MCP server closes it after an hour without a call.
- **Web pages run their scripts in a browser on your computer.** Lightpanda is a young program. For websites that you do not trust at all, run Pacenote in a container or on a separate computer.

## What leaves your computer

- To the AI you chose: the task, the notes and texts of the pages, what was done so far, and in the cases above a picture of the screen. Cookies and saved sign-ins are never sent there.
- To the websites: what a browser sends when a person clicks and types there.
- To GitHub: the download of Lightpanda, once.

Pacenote sends nothing to its makers. The usage statistics of Lightpanda are switched off. A replay (`--report`) contains the pages as the AI saw them. Look at it before you pass it on.
