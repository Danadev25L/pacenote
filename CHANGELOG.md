# Changelog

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
