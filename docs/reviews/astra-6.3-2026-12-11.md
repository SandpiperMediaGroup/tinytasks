# TinyTasks — Repository code review

## Overall assessment

TinyTasks has a sensible architecture for a local-first desktop application, with a shared Rust storage layer, a Tauri desktop interface, and a standalone MCP server. The strongest parts are the archive recovery journal, modern MCP request deduplication, and explicit handling of stale task references in newer operations. The biggest risks are **silent data loss, Markdown serialization that changes task meaning, and inconsistent concurrency protections across the desktop and MCP interfaces**. I would address the High-severity findings before expanding the feature set or recommending the application for important shared task lists.

**Review scope:** Rust application and storage code, frontend JavaScript, Tauri configuration and capabilities, platform-specific integrations, MCP contracts, testing scripts, CI workflows, and supporting documentation.

This was a read-only static review. I did not modify files, run builds, execute tests, or launch the application. I checked relevant platform behavior against upstream documentation where necessary. Findings marked **Needs verification** require runtime confirmation.

| Severity | Findings |
|---|---:|
| Critical | 0 |
| High | 8 |
| Medium | 11 |
| Low | 3 |
| **Total** | **22** |

---

# High severity

## H1. Switching folders can silently abandon an unreadable task list

**File:** `src/store.rs:102–137`

`use_folder()` suppresses errors when reading the existing task file.

```rust
let current = fs::read_to_string(&old).unwrap_or_default();
```

An unreadable file is treated as an empty list. The application then writes the destination file, updates the selected location, and reports success.

**Failure scenario:** A user keeps 150 tasks in OneDrive. OneDrive becomes temporarily unavailable, and the user selects a local folder. TinyTasks creates an empty list there and switches to it without explaining that the original tasks could not be copied.

The original file may still exist, but subsequent work now goes into a separate list.

**Suggested fix:** Propagate read errors and distinguish an uninitialized default file from an unavailable existing store. Require an explicit choice before starting a separate list when the previous one cannot be read.

**Test gap:** Simulate missing, permission-denied, and invalid-UTF-8 source files during folder changes. Verify the selected location remains unchanged on failure.

---

## H2. Task titles and legacy MCP links can corrupt the Markdown structure

**Files:**

- `src/store.rs:500–535, 573–669, 685–732`
- `src/mcp.rs:281–304, 327–356`
- `src/agent_state.rs:523–555`

The Markdown serializer writes task titles directly into a format where certain text has structural meaning. The parser subsequently interprets portions of those titles as metadata, tags, or comments.

For example, a title containing `@parent(7)` can turn into a subtask after reloading. A title containing an HTML comment opener can cause the parser to hide subsequent content.

The legacy MCP interface also accepts links containing embedded line breaks. The serializer escapes parentheses in links but does not remove those line breaks.

**Failure scenario:** A user creates a task titled “Document the @priority(1) syntax.” After saving and reopening the file, the title changes and the task acquires a priority. More seriously, certain comment-like content can make subsequent tasks disappear from the application.

**Suggested fix:** Introduce an unambiguous escaping convention for literal task content. Apply the same validation to every write interface, including legacy MCP operations, and reject structural line breaks in scalar metadata.

**Test gap:** Add round-trip tests asserting that arbitrary valid titles, links, and agent names retain their original values and cannot change unrelated task records.

---

## H3. Deleting or archiving a list can include unrelated sections

**Files:**

- `src/store.rs:193–215, 224–239`
- `src/store.rs:500–570`
- `src/store.rs:267–272, 301–315, 1621–1638`

There are two independent Markdown parsers. `parse()` determines which tasks the application displays, while `sections()` determines the raw file ranges removed by list deletion and archiving.

They disagree about indented task details.

`parse()` consumes indented lines as task details without interpreting their Markdown structure. `sections()` examines those same lines for code fences and HTML comments.

**Failure scenario:** A task in list A contains an indented opening code fence in its details, without a matching closing fence. The application still recognizes list B and its tasks. The section scanner can treat list B's heading as hidden and include it in list A's raw range.

Deleting list A can therefore delete list B too.

**Suggested fix:** Use one parser that records source byte ranges for tasks, headings, comments, and sections. Make destructive operations consume those ranges. Reject destructive operations when the file structure is ambiguous.

**Test gap:** Add deletion and archive tests with indented Markdown fences, HTML comments, nested examples, and incomplete details.

---

## H4. Reused numeric task IDs can redirect edits and deletions to another task

**Files:**

- `src/store.rs:807–825, 998–1002, 1161–1169`
- `src/desk.rs:132–136`
- `src/app.rs:411–430, 489–523`
- `src/mcp.rs:391–399`
- `ui/app.js:286–294, 1082–1095`

New IDs are calculated using the highest current ID plus one. Deleted IDs can be reused when they belonged to the highest-numbered task.

The newer MCP interface has immutable UID checks, but desktop edits, completion, deletion, and legacy MCP operations generally use only the numeric ID.

**Failure scenario:**

1. A sticky note is editing task 42.
2. An agent deletes task 42.
3. Another task is created and receives ID 42.
4. The sticky note saves its original draft.
5. The new task receives the old task's content.

The 550 ms delay before completing a top-level task also creates an unnecessary opportunity for this race.

**Suggested fix:** Persist a monotonically increasing ID high-water mark. Assign immutable UIDs to desktop-created tasks and require UID checks for mutations. Include store identity in long-lived editing sessions.

**Test gap:** Exercise deletion, recreation, and delayed saves across two independently acting clients.

---

## H5. Concurrent edits silently overwrite newer changes

**Files:**

- `ui/app.js:1056–1117, 1122–1156`
- `src/app.rs:411–431`
- `src/store.rs:1097–1119`

The inline editor captures the original task object and submits the edited field without checking whether that field changed elsewhere during editing.

The optional `expected_source` guard covers drag operations and only compares list membership, parent, and completion state.

The file lock serializes writes, but does not prevent stale edits.

**Failure scenario:** The user opens a task's details in a sticky note. An agent adds important deployment instructions to those details. The user finishes editing the original text, overwriting the agent's additions without any warning.

**Suggested fix:** Send the original field value or a field-level revision alongside the new value. Compare it inside the storage lock and return a conflict if it changed. Preserve the draft and offer a way to reconcile the two versions.

**Test gap:** Existing UI tests exercise refresh during editing and failed saves. Add same-field concurrent edits and verify that both versions remain recoverable.

---

## H6. Quitting and stacking sticky notes can discard unsaved work

**Files:**

- `src/app.rs:119–125, 135–146`
- `src/stacks.rs:94–103`
- `ui/app.js:1292–1303`
- `ui/stickies.js:119–140, 185–204`

On quit, the backend emits a save request and unconditionally exits after 400 ms. It receives no acknowledgment that the windows saved successfully.

The frontend's `flushEdits()` also ignores unsuccessful return values and catches exceptions silently.

Stacking introduces another loss path. The dragged window is destroyed immediately, and the destination may reload without completing its active edit.

**Failure scenario:** A user types detailed instructions into a sticky note, then drags it onto another note. The custom drag prevents normal focus behavior, and the source window is destroyed without explicitly saving the editor.

A similar loss occurs when quitting during a failed or slow save.

**Suggested fix:** Implement a coordinated save-before-close protocol. Require successful acknowledgments from affected windows before destroying, reloading, stacking, or quitting. Preserve recoverable drafts if a save fails.

**Test gap:** Cover active drafts during stacking, unstacking, native close, tray quit, slow storage, and failed saves.

---

## H7. AI access fails open when the access setting cannot be read

**Files:**

- `src/assistants.rs:13–18, 193–198`
- `src/mcp.rs:42–45`
- `ui/assistants.js:39–51`

The authorization check effectively treats every read failure as permission to access tasks.

```rust
.map(|s| s.trim() != "off")
.unwrap_or(true)
```

Only an exact `off` value disables access. Permission failures, malformed data, empty files, and unexpected read errors all enable it.

The setting itself is written directly, allowing an interrupted write to leave an empty file.

**Failure scenario:** A user disables AI access. The marker later becomes unreadable or truncated. A running MCP server accepts tool calls again, including operations that read and delete tasks.

**Suggested fix:** Distinguish a genuinely absent initial setting from an unreadable or malformed setting. Fail closed on unexpected errors, write the setting atomically, and display an actionable configuration error.

**Test gap:** Exercise actual MCP calls with missing, truncated, malformed, unreadable, and explicitly disabled access settings.

---

## H8. Temporary-file handling risks overwriting unrelated files and weakening permissions

**Files:**

- `src/store.rs:349–365`
- `src/assistants.rs:105–116`
- `src/stickies.rs:113–125`

Several persistence paths use predictable temporary filenames and create or truncate them without ensuring that they are newly created regular files.

The task store also replaces existing files with newly created files without preserving their original permissions.

This is particularly significant for assistant configuration files, which may contain credentials for other integrations.

**Failure scenario:** A private configuration file with restrictive Unix permissions is replaced by a temporary file created with broader default permissions. In a shared writable directory, an existing temporary-file link can also redirect a write to an unintended destination.

Rust documents both the default Unix creation mode and the guarantees provided by exclusive file creation. [Unix OpenOptionsExt](https://doc.rust-lang.org/std/os/unix/fs/trait.OpenOptionsExt.html) · [OpenOptions::create_new](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html#method.create_new)

**Suggested fix:** Centralize atomic file replacement. Use exclusive, unique temporary files in the destination directory, apply restrictive permissions, preserve existing security attributes where appropriate, and validate file types before replacement.

**Test gap:** Add Unix permission-preservation and temporary-file collision tests, plus Windows ACL preservation checks.

---

# Medium severity

## M1. A failed archive can block the entire application indefinitely

**Files:**

- `src/store.rs:102–105, 157–171, 287–314`
- `src/store.rs:1540–1577`

Once `archive-pending.json` exists, ordinary reads, changes, and folder switching attempt recovery first.

If the archive remains unwritable, or either file has changed independently, recovery returns an error. There is no application-level recovery or cancellation path.

**Failure scenario:** An archive operation fails because `archive.md` is read-only. Although `tasks.md` is intact, subsequent list reads and even attempts to select another folder can fail until the underlying problem is resolved manually.

**Suggested fix:** Allow safe read-only access to the preserved active file during recovery. Add an explicit recovery interface supporting retry, inspection, and safe cancellation when the archive has not been committed.

Existing tests cover eventual recovery after permissions are restored. Add tests for persistent failure and recovery through the desktop UI.

---

## M2. Switching to an empty but initialized store can corrupt agent metadata

**Files:**

- `src/store.rs:110–136, 741–757`
- `src/agent_state.rs:67–97`

Folder switching decides whether a destination already contains a list by checking for parsed tasks.

A valid store can have zero tasks while retaining named lists, question history, request receipts, and a store UUID.

When both source and destination have content but the destination has no tasks, the code concatenates the two files.

**Failure scenario:** A user selects an existing cloud store containing empty lists and historical metadata. Their local store also has agent metadata. The resulting file contains two agent-state comments, and subsequent metadata-aware operations reject it.

**Suggested fix:** Recognize an initialized store through its metadata and section structure. Never concatenate independent store envelopes. Treat existing initialized stores as separate destinations.

---

## M3. The selected task location can silently revert to the default

**Files:**

- `src/store.rs:76–83, 136, 145–153`

`location()` falls back to the default file for every error reading the saved location, including corruption and permission failures.

The location setting is written directly with `fs::write`, without atomic replacement.

**Failure scenario:** An interrupted write leaves the location marker empty. The next MCP request writes to `~/.tinytasks/tasks.md` while the user's real task file remains in Dropbox. Different clients can continue operating on different lists.

**Suggested fix:** Return an explicit location-resolution error for unreadable or malformed existing settings. Write the selected path atomically and validate it before committing the switch.

---

## M4. Temporary storage unavailability permanently forgets sticky-note layouts

**Files:**

- `src/app.rs:99–104`
- `src/stickies.rs:329–341`

During startup, a failed task-store load becomes an empty title map.

Sticky-note restoration interprets missing titles as deleted tasks and removes their persisted entries.

**Failure scenario:** TinyTasks starts before the user's cloud drive is mounted. Every saved sticky note and stack is forgotten. When the drive becomes available, the tasks return, but the user's window arrangement is gone.

**Suggested fix:** Restore or prune sticky notes only after a successful task-file read. Retry restoration when an unavailable store becomes accessible.

---

## M5. Windows unstacking uses a synchronous command to create a webview

**Files:**

- `src/stacks.rs:121–142`
- `src/stickies.rs:210–235`
- `src/app.rs:661–675`

**Needs verification on Windows.**

`unstack()` is a synchronous Tauri command that calls `stickies::open()`, which constructs a new `WebviewWindowBuilder`.

The other primary window-opening commands are asynchronous, avoiding this particular issue.

The repository's locked Tauri version explicitly documents a Windows deadlock hazard when creating webview windows from synchronous commands. [Tauri 2.12.5 source](https://docs.rs/tauri/2.12.5/src/tauri/webview/webview_window.rs.html)

**Failure scenario:** A Windows user selects Unstack from a sticky-note menu and the application becomes unresponsive.

**Suggested fix:** Make `unstack` asynchronous and use the same window-creation strategy as `open_note`. Avoid committing the changed stack until the destination window has been created successfully.

**Test gap:** The existing sticky-note browser tests mock this command and cannot detect a native WebView2 deadlock.

---

## M6. Assistant configuration changes can overwrite concurrent updates

**File:** `src/assistants.rs:105–165`

Assistant configuration is read, parsed, modified, backed up, and replaced without checking that the original file is still the version that was read.

The backup filename is also reused on every change.

**Failure scenario:** Claude Code updates its configuration while TinyTasks is enabling its MCP integration. TinyTasks writes an older snapshot containing its own change, discarding the assistant's newly saved settings.

**Suggested fix:** Retain the original file digest, check it again immediately before replacement, and reject or retry conflicting modifications. Use a configuration-specific lock where possible and retain recoverable backups.

---

## M7. Desktop IPC commands have substantially broader access than required

**Files:**

- `src/app.rs:41–55, 693–702`
- `src/assistants.rs:193–205`
- `capabilities/default.json:1–13`
- `build.rs:1–3`

All application commands are registered globally. Sensitive commands generally do not verify which window invoked them.

The existing capability files restrict framework permissions but do not establish equivalent application-command restrictions. Tauri documents that application commands are available to all application windows by default. [Tauri capabilities](https://v2.tauri.app/security/capabilities/)

**Failure scenario:** If a frontend window develops a script-injection vulnerability, that window could invoke commands outside its intended role, including assistant configuration changes, task deletion, and human question submission.

I did not identify a confirmed script-injection chain in the current frontend. The issue is the unnecessary privilege available if a window is compromised.

**Suggested fix:** Scope application commands through Tauri's application manifest and capabilities, with additional backend window-label checks for sensitive operations. Restrict settings changes to Settings and Welcome, and human question submission to task windows.

---

## M8. Deleting a task retains its original content in the active file

**Files:**

- `src/agent_state.rs:182–231`
- `src/store.rs:1161–1169`
- `src/questions.rs:419–446`
- `ui/app.js:911–919`

Modern write receipts persist the full canonical request and original result inside the hidden agent-state comment.

Deleting a task removes its visible Markdown record but does not remove its creation request. That request can contain the title, detailed instructions, links, and other sensitive information.

This retention is intentional in the current request-ledger specification, but the user-facing deletion behavior does not explain it.

**Failure scenario:** An agent accidentally includes confidential information in task details. The user deletes the task, believing the information has been removed. It is still present in the active file and continues syncing to other computers.

**Suggested fix:** Store a canonical input digest wherever the original payload is unnecessary for replay. Document retention clearly and provide an explicit privacy-oriented purge operation with defined replay consequences.

---

## M9. Full-file processing and repeated IPC calls will scale poorly

**Files:**

- `src/store.rs:157–181, 878–883, 1582–1589`
- `src/agent_state.rs:67–141, 325–366`
- `src/app.rs:291–299, 434–437, 693–697`
- `ui/app.js:95, 273, 716–718, 1137–1150, 1899`
- `ui/questions.js:4–15`

A routine refresh performs separate operations for tasks, list names, desk state, and question data. Each can reread and reparse the complete task file.

Question loading repeats this process for every batch of 200 tasks. Rendering also repeatedly scans the entire task array to find children and per-list counts.

The request ledger grows indefinitely, so even a small visible list can have a large underlying file.

Most Rust commands performing these operations are synchronous. Tauri documents that synchronous commands execute on the main thread. [Tauri async commands](https://v2.tauri.app/develop/calling-rust/#async-commands)

**Failure scenario:** A long-running installation accumulates thousands of completed tasks and request receipts. Opening the application, switching focus, or editing a task triggers multiple full-file parses and repeated array scans, producing visible UI stalls.

**Suggested fix:**

- Return a coherent desktop snapshot from one storage read.
- Move file parsing and blocking persistence into worker tasks.
- Index tasks by ID, parent, and list.
- Cache parsed state by file revision.
- Benchmark large stores with substantial agent history.

---

## M10. Question pagination can generate cursors the server refuses to accept

**Files:**

- `src/agent_state.rs:26–45, 258–324`
- `src/questions.rs:269–285`
- `src/mcp.rs:404, 426`

The cursor includes the complete filter object, encoded as hexadecimal JSON. The decoder rejects cursors longer than 4,096 characters.

The source object permits a URL of up to 2,048 characters, in addition to a title, client ID, conversation ID, and other fields.

A valid request can therefore produce a cursor longer than the accepted maximum.

**Failure scenario:** An agent polls responses using a long but valid conversation URL. The first page returns successfully with `has_more: true`. Passing the returned cursor to retrieve the second page produces `invalid_request`.

**Suggested fix:** Encode a fixed-size SHA-256 digest of canonical filters in the cursor instead of embedding the complete filter object. Enforce the cursor bound when generating it.

**Test gap:** Paginate with maximum-length valid source fields, Unicode content, and multiple pages.

---

## M11. Legacy MCP updates can separate a subtask from its parent's list

**Files:**

- `src/mcp.rs:327–357`
- `src/store.rs:1097–1139`
- `src/agent_state.rs:485–490`
- `ui/app.js:1717–1735`

The modern MCP interface rejects moving an individual subtask to another list. The desktop interface redirects such moves to the parent.

The legacy `update_task` operation accepts an individual child's `chat` change without that protection.

**Failure scenario:** A child belonging to an Engineering task is moved into a Marketing Markdown section while retaining its Engineering parent ID. Archiving Marketing removes the child from the Engineering task, even though the user never archived its parent.

**Suggested fix:** Enforce the parent/list relationship inside `List::update()` or a shared family-movement operation. Ensure every caller observes the same invariant.

---

# Low severity

## L1. Windows notification setup dereferences an unchecked allocation

**File:** `src/notify.rs:88–95`

The Windows shortcut registration code calls `CoTaskMemAlloc` and immediately passes its result to `copy_nonoverlapping`.

Microsoft explicitly states that allocation failure returns `NULL`, including for small allocations. [CoTaskMemAlloc documentation](https://learn.microsoft.com/en-us/windows/win32/api/combaseapi/nf-combaseapi-cotaskmemalloc)

**Failure scenario:** Under severe memory pressure, shortcut initialization invokes undefined behavior instead of returning a recoverable notification error.

**Suggested fix:** Check the returned pointer and return an out-of-memory error before performing the copy.

---

## L2. Copy All Sticky Notes can omit notes while reporting success

**Files:**

- `src/arrange.rs:14–29`
- `src/store.rs:1188–1195`
- `ui/stickies.js:14–43`

The copy operation excludes hidden windows and looks up tasks using the regular UI list, which omits top-level tasks completed more than seven days ago.

The success notification uses the original number of requested IDs, even when some of those IDs were filtered out during copying.

**Failure scenario:** Three sticky notes are open, including one completed eight days ago. The application copies two notes while telling the user that three were copied.

**Suggested fix:** Fetch the requested sticky-note tasks directly from the unrestricted store. Define whether hidden notes belong in Copy All, and report the number actually copied.

---

## L3. CI omits important regression suites and backend checks

**Files:**

- `.github/workflows/ui.yml:3–9, 25–34`
- `.github/workflows/windows-release.yml:3–9, 50–53, 97–101`
- `scripts/ui-smoke.cjs:893–900`
- `scripts/stickies-smoke.cjs:1–160`
- `scripts/welcome-smoke.cjs:1–160`

The pull-request workflow runs the main UI smoke suite, but does not invoke the standalone sticky-note or welcome-screen suites.

Rust tests and real MCP smoke checks appear in the manually dispatched Windows release workflow. Backend-only pull requests do not match the UI workflow's path filter.

**Failure scenario:** A change breaks Markdown persistence or Windows MCP behavior. The pull request receives no applicable automated backend check, and the regression is discovered during release preparation.

**Suggested fix:** Add pull-request Rust and MCP checks, run both standalone browser suites, and include Windows and macOS native integration coverage for window lifecycle and storage behavior.

---

# Additional test coverage priorities

The repository already contains useful tests for Markdown round trips, archive recovery, subtask ordering, request replay, planning leases, and question validation. The biggest gaps are interactions between those components.

| Risk area | Regression test to add |
|---|---|
| Markdown integrity | Property-based round trips for arbitrary task text and metadata |
| Destructive list operations | Compare parsed task ownership against raw deletion and archive ranges |
| Concurrent editing | Two clients modifying the same task, including deletion and ID reuse |
| Folder switching | Unavailable source, initialized empty destination, corrupted location marker |
| Recovery | Permanently failed archive with continued access to original tasks |
| Security | Disabled AI access under malformed and unreadable settings |
| Native windows | Closing, stacking, unstacking, and quitting with unsaved drafts |
| Persistence | File permissions, interrupted replacement, and existing temporary files |
| Performance | Large task histories, thousands of receipts, and many open sticky notes |
| Platform behavior | Real Windows WebView2 and macOS window lifecycle tests |

---

# Top 5 things I would fix first

| Priority | Fix | Why |
|---|---|---|
| **1** | Unify Markdown parsing and make serialization safe | Prevents unrelated tasks from disappearing or being deleted. |
| **2** | Introduce immutable identity and conflict checks across all mutations | Prevents stale clients from modifying the wrong task or overwriting newer edits. |
| **3** | Make folder switching and location persistence fail safely | Prevents silent list abandonment, divergent stores, and metadata corruption. |
| **4** | Implement reliable save-before-close and sticky-note lifecycle handling | Prevents loss of user-entered work during ordinary desktop interactions. |
| **5** | Harden AI access and filesystem writes | Protects task privacy, assistant configurations, and local file integrity. |

**Bottom line:** The application has a solid foundation, particularly in its newer MCP transaction model. The most valuable engineering investment would be extending those same integrity guarantees to the Markdown parser, desktop operations, folder management, and native window lifecycle.