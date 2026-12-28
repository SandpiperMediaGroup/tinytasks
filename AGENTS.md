# Working on TinyTasks

Instructions for coding agents (Claude Code, Codex, Cursor and others) working in this repository.
The rules that outrank everything here are in [.specify/memory/constitution.md](.specify/memory/constitution.md).
To install TinyTasks or connect it to an AI app, follow [docs/agent-setup.md](docs/agent-setup.md) instead.

## Write a spec first

A new feature gets a spec, plan and tasks in `specs/NNN-short-name/` before any code, using
[Spec Kit](https://github.com/github/spec-kit) (`.specify/`, skills in `.agents/skills/speckit-*`).

- Read the existing specs first. If one already covers the area, update it instead of starting another.
- Match the size of the feature. A large one gets `spec.md`, `plan.md` and `tasks.md`, plus research
  or contracts when they help. For a small one, `spec.md` with the plan inside it and `tasks.md` is enough.
- Use the next free number, counting specs in open pull requests, and add the spec to
  [specs/README.md](specs/README.md).
- A feature shared with TinyNotes gets a spec here too. It can be short and link to the TinyNotes one,
  but it says what differs in TinyTasks.
- Keep the spec true as you build: check off tasks, and record what was tested and what wasn't.
- Bug fixes, small polish, wording, docs and releases don't need a spec. If a fix changes behavior
  that a spec describes, update that spec in the same pull request.

## What this is

TinyTasks is a desktop to-do list, kept in a Markdown file, for the things AI agents need a person to
do. It is the sibling of [TinyNotes](https://github.com/SandpiperMediaGroup/tinynotes), and the two
should look and behave alike: same themes, menus, sizes, sticky notes and agent setup.

- **Rust + Tauri 2** in `src/`:
  - Tasks: `store.rs` (reading and writing the task file), `desk.rs` (My Desk), `merge.rs` (two edits
    of the same text), `questions.rs` (questions from agents), `fsutil.rs` (replacing a file in one step).
  - Windows and menus: `app.rs` (windows, tray and commands), `menu.rs`, `startup.rs`, `appicon.rs`,
    `trayicon.rs`, `traypreview.rs`, `clipboard.rs`.
  - Sticky notes: `stickies.rs`, `stacks.rs`, `arrange.rs`, `corner.rs`, `layers.rs`,
    `agent_stickies.rs` (the running app does what the sticky note MCP tools ask).
  - Agents: `mcp.rs` (the `tinytasks mcp` stdio server), `agent_state.rs`, `assistants.rs` (connects AI
    apps' MCP settings), `launch.rs`, `notify.rs`.
  - Updates: `updates.rs` (the release check), `selfupdate.rs` (installing updates), `otherapps.rs`
    ("Our other apps" in About).
- **Vanilla JavaScript UI** in `ui/` with no build step. `app.js` runs the main window, `desk.js` My
  Desk and `stickies.js` sticky notes. `settings.html`, `basics.html`, `welcome.html` (the first-start
  guide) and `tray-preview.html` are their own windows.
- **Shared files.** `src/selfupdate.rs`, `src/otherapps.rs`, `ui/about.js` and
  `scripts/updater-manifest.py` are shared word for word with TinyNotes: change both copies.

## Rules

- Never lose or rewrite what the user didn't edit. Saving keeps other tasks, notes, IDs and unknown
  `@tags` exactly as they were, and grouping or sorting in the window never reorders the file.
- Only the user accepts or declines a My Desk suggestion, or sends an answer to an agent's question.
- Subtasks nest one level.
- Settings and app-only state for this computer go in `~/.tinytasks`, not in the task file.
- Match TinyNotes for small details: sizes, spacing, colors, menus and wording. Task sticky notes are
  deliberately smaller than TinyNotes' notes.
- Don't add keyboard shortcuts, or shortcut labels in new interface, unless asked.
- Content never moves to make room for a scrollbar or a hover control.
- Interface text is plain, short and sentence case, except for names of views like My Desk and All Tasks.
- Keep it tiny. Leave out anything the feature doesn't need.

## Checks

Run what matches your change, and say what you ran:

```bash
cargo test                                   # the task file, subtasks, My Desk, merging, updates
cargo build && python3 scripts/mcp-smoke.py  # the MCP protocol
python3 scripts/agent-workflow-smoke.py      # planning, questions and other agent tools (after cargo build)
node scripts/ui-smoke.cjs                    # main UI with a mocked backend; also runs every *-interactions.cjs
node scripts/stickies-smoke.cjs              # sticky notes: fitting a task, copy, rolling up, stacks
node scripts/sync-smoke.cjs                  # a task open in two windows: saves show in both, no edit lost
node scripts/welcome-smoke.cjs               # first start, theme cards, theme contrast
node scripts/tray-preview-smoke.cjs          # the tray's hover preview
```

The UI scripts need Playwright. They use a mocked backend, so they don't prove native behavior such as
the tray, notifications, window stacking or quitting; say so when a change depends on those. On Linux,
building needs `libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev libxdo-dev`.

## Docs to keep current

- `README.md` for anything a user sees (screenshots come from `node scripts/docs-screenshots.cjs`).
- `ui/settings.html` keyboard shortcuts if one is added or changed.
- `ui/basics.html` when a basic workflow changes.
- `docs/agent-setup.md` when MCP tools or setup change, and `docs/my-desk.md`,
  `docs/lists-and-navigation.md` or `docs/agent-questions.md` when those features change.
