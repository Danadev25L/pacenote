# Changelog

## 2.0.2

Repairs for slow internet lines and for busy computers.

- **A download that breaks off goes on where it was.** Lightpanda is about 90 MB. Before, it began again from zero. What has arrived is kept, also if you stop the program. Several programs share one download.
- **An AI does not wait for ever.** If the browser is not there yet, its first question gets an answer after 40 seconds: how much has arrived, and that it goes on by itself. Many AI programs stop a tool after a minute and then only show an error.
- **`pacenote setup` downloads the browser as well**, so that the first question does not have to wait for it.
- `pacenote install` shows how far it is.
- **In Chrome, a click that opens a page is no longer over too early.** After a page has asked for another one, a busy Chrome can need a moment before it starts to load it. In that moment Pacenote could think that the click had done nothing, and an AI might have clicked a second time. Now it waits for that moment, up to 2.5 seconds.

## 2.0.1

Repairs for sealed pages of the library, which must not send anything that the gate has not seen. The command and the MCP server work as before.

- **A page that is being closed sends nothing any more.** In Chrome the gate went down a moment before the page did, and a page that was still loading could send something in that moment. Now its scripts and workers end first.
- **Closed shadow roots open no windows.** If such a part stood in the HTML of the page itself, a link or a form in it could open a new window without a gate. Now `Session` presses the thing it has found itself, instead of whatever lies under the mouse, and the scripts of the page cannot do it either.
- **Chrome loads no pages ahead.** With `<link rel="prerender">` a page could let Chrome open an address in a hidden page without a gate.
- **Chrome sends no reports** about a page to its website (`Reporting-Endpoints`, `Report-To`, `NEL`).
- `guard::Secret` does not print the password with `{:?}`.

## 2.0.0

Pacenote is written in Rust now. For people who use the command or the MCP server, almost nothing changes: the commands, the options, the files in `~/.pacenote` and the notes are the same.

- **One program.** It needs no Node.js any more. There are programs for macOS and Linux, each for ARM and Intel, and one for Windows, which nobody has tried on a real Windows yet.
- **New ways to install it:** a script, Homebrew, or `cargo install`.
- **A Rust crate** takes the place of the JavaScript library. What it offers is in [docs/api.md](docs/api.md).
- **Gone: `notesFor` and `elementAt`,** the notes for a page that you control with Playwright or Puppeteer. If you need them, stay on [version 1](https://github.com/Danadev25L/pacenote/tree/v1.0.0). It is a JavaScript library and still works.
- **What you have stays.** Remembered ways and saved sign-ins of version 1 are read as they are. Only the old command has to go: `npm uninstall -g pacenote`. Otherwise your terminal may go on finding version 1. Then run `pacenote setup` once more, so that your AI programs start the new version.
- **The guard asks more often.** Ending a subscription, a membership or a contract needs a yes too, also when the button says "End", "Terminate" or "Stop", and in several other languages. Version 1 does not ask there.

## 1.0.0

The first version.

- **Notes instead of whole pages.** An AI gets the part of a page that matters for its task, in about 1,000 tokens. `find` and `read` bring the rest when it is needed.
- **Remembered ways.** What went well is saved with blanks and walked by itself the next time. If a website has changed, the AI does the one step that no longer fits, and the way is saved again.
- **Answers without an AI.** On a known way, the answer is read from the page where it stood last time.
- **The command `pacenote`:** tasks, `notes`, `read`, `batch`, `routes`, `login`, `setup`, `install`, `doctor`.
- **An MCP server** with the tools `browse`, `remember` and `do_task`. `pacenote setup` connects it with Claude Code, Codex, Gemini CLI, opencode, Cursor, VS Code, Windsurf and Claude Desktop.
- **A JavaScript library** with types, also for pages of Playwright and Puppeteer.
- **A guard.** Paying, deleting, sending, uploading files and changing who has access need a yes from a person. A file that the task names may be uploaded without a question. Passwords are placeholders for the AI. Texts that try to give orders are marked.
- **A replay** of every run as one HTML file, and remembered ways as Playwright scripts.
- **Browsers:** Lightpanda, which it downloads itself, or Chrome. Where Lightpanda does not start, Chrome steps in.
- **AI:** Claude through its API or the `claude` command. Also OpenAI, Google Gemini, OpenRouter, Ollama, and every server that speaks the OpenAI format.
