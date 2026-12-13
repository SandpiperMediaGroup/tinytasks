# TinyTasks text-entry audit

**29 findings · 7 high · 15 medium · 7 low**

The biggest opportunities are caret placement, editing without layout changes, continuous quick entry, and preserving the user's work across saves and synchronization. Several problems affect ordinary editing even without an agent or second window involved.

## Scope and verification

I audited the TinyTasks frontend, its Rust persistence and synchronization paths, and the equivalent TinyNotes implementations in the sibling checkout. I also reviewed the existing smoke tests.

I used the supplied `AGENTS.md` instructions. There was no physical `AGENTS.md` in the TinyTasks checkout, so I also read the sibling TinyNotes instructions.

**Verification limits** — This is a source-level audit with targeted, in-memory JavaScript reproductions. I reproduced the composition-event bubbling, selection mapping, stale merge, and pending-save cancellation problems using the actual handler code. I did not run a rendered desktop session, measure frame timings, or exercise a native IME. Layout and WebView-dependent findings are identified accordingly.

No files were modified. Both requested exclusions are omitted. No new keyboard shortcuts are proposed.

Severity reflects how frequently someone using the affected workflow would encounter the problem.

| Severity | Meaning |
|---|---|
| **High** | Felt during routine use or nearly every occurrence of the affected interaction |
| **Medium** | Felt repeatedly in a particular workflow, content type, or input method |
| **Low** | Occasional edge case, uncommon interaction, or smaller consistency issue |

### Surface inventory

| Surface | Implementation |
|---|---|
| Quick add | Auto-growing textarea |
| New subtask | Dynamically created auto-growing textarea |
| Task and subtask titles | Display text replaced with an auto-growing textarea |
| Task details | Formatted display paragraphs replaced with a plain textarea |
| Sticky notes | Shared task editors with separate sizing, folding, and stacking behavior |
| Written answers to agent questions | Dynamically created, resizable textarea |
| Search | All Commands search input. TinyTasks has no separate task-content search field |
| List creation | Sidebar input and separate floating input when moving a task |
| List rename | Native HTML dialog with a text input |
| Settings and Welcome | Checkboxes, switches, radio buttons, and read-only configuration text. No editable text fields |

All unqualified file paths below refer to TinyTasks. TinyNotes paths are explicitly marked.

---

## 1. Task titles and details

### TT-01 · High · Clicking text always puts the caret at the end

**Surface:** Task titles, subtask titles, details, sticky notes.

**Experience:** Clicking a typo in the middle of a sentence opens the editor with the caret at the end. The user has to locate the same word and click again. Long descriptions make this particularly frustrating.

**Evidence:** `ui/app.js:213–220`, `1113–1132`, `1224–1225`. The click handler discards its coordinates, replaces the displayed content, then explicitly sets both selection endpoints to the text length.

**Suggested fix:** Capture the clicked text offset before replacing the display element and restore it in the textarea. Account for transformed Markdown links and paragraph boundaries, or keep a persistent editing surface.

### TT-02 · High · Titles change the row layout when editing begins

**Surface:** Main-window task and subtask titles.

**Experience:** A short title and its metadata can fit on one line until the user clicks the title. Editing then pushes the metadata onto another line, moving the tasks below, and saving moves everything back.

**Evidence:** `ui/style.css:448–454`, `83–89`. At container widths of 480px and above, `.text:has(.edit-title) .title` forces a full-width flex basis. The editor also adds bottom padding and a border.

**Suggested fix:** Preserve the title's existing available width and metadata placement during editing. Draw the editing indicator with an inset shadow or outline that does not change geometry.

### TT-03 · High · Multi-line details change height when entering and leaving edit mode

**Surface:** Task details, subtask details, sticky descriptions.

**Experience:** Clicking a description can compress its paragraphs, expand previously hidden whitespace, or change its wrapping before the user types anything. Saving reverses the change.

**Evidence:** `ui/app.js:259–261`, `1122–1132`; `ui/style.css:848–849`, `902–904`. Display mode removes blank lines and adds 12px between paragraphs. Edit mode displays the original text with ordinary textarea line spacing.

**Suggested fix:** Give display and editing modes the same newline interpretation, line height, and paragraph spacing. Preserve intentional blank lines in both modes.

### TT-04 · High · Saving or cancelling destroys keyboard focus

**Surface:** Task titles, details, subtasks, sticky notes.

**Experience:** After saving a title, saving details, or pressing Escape, the focused editor disappears. Keyboard navigation can restart elsewhere because no corresponding task control receives focus. Tab-based movement can also lose its destination when the blur-triggered save rebuilds the list.

**Evidence:** `ui/app.js:1159–1162`, `1170–1175`, `1217–1225`, `592–609`, `1246`. A suitable `focusTask()` helper already exists at `1675–1683`, but these paths do not use it.

**Suggested fix:** Restore focus to the corresponding title or details control following keyboard completion or cancellation. For pointer and Tab navigation, preserve the user's intended destination across the rebuild.

### TT-05 · High · Selecting a title can start dragging the task

**Surface:** Task and subtask titles.

**Experience:** Dragging across words to select them can move the entire task instead. Subtask titles explicitly disable selection, while main task titles advertise selectable text but intercept the initial pointer event.

**Evidence:** `ui/app.js:364–370`, `398–412`, `1001–1019`; `ui/style.css:429–430`, `657–659`. Both drag handlers call `preventDefault()` before the five-pixel drag threshold and permit title-text targets.

**Suggested fix:** Exclude editable and selectable text from row drag initiation. Keep dragging available through the existing non-text portions of the row.

### TT-06 · Medium · Hover controls can obscure the title and caret

**Surface:** Task titles with details or My Desk indicators.

**Experience:** Hovering or focusing the row can cover the right end of a long title, including text currently being edited. The overlay can also steal clicks intended to place the caret.

**Evidence:** `ui/app.js:168–177`; `ui/style.css:855–866`, `930–935`. The controls are absolutely positioned to the left of the status area and paint a background gradient over the title. The timestamp itself retains its layout slot correctly.

**Suggested fix:** Keep hover controls out of the editor's text rectangle, or suppress the overlay during title editing. Maintain exactly the same title width before, during, and after hover.

### TT-07 · Medium · Every keystroke forces textarea layout measurement

**Surface:** Quick add, new subtasks, titles, details, sticky notes.

**Experience:** Longer descriptions and rapid typing risk becoming less responsive. Auto-growing fields are reset and measured synchronously on every input event, including intermediate composition updates.

**Evidence:** `ui/app.js:468–472`, `486–487`, `1131–1132`, `1310–1317`. `fitEntry()` reads client geometry, writes `height: auto`, reads `scrollHeight`, then writes the new height.

**Suggested fix:** Use native content-based sizing where supported, with a measured fallback that batches work and only changes height when necessary. Preserve caret visibility and scrolling while shrinking as well as growing.

### TT-08 · Medium · Details have no list or checklist editing behavior

**Surface:** Task and sticky-note details.

**Experience:** Typing `- [ ] Call client` and pressing Enter produces an ordinary blank line. Tab leaves the editor and can save it, while Backspace removes individual marker characters. Users accustomed to TinyNotes have to reconstruct every marker manually.

**Evidence:** `ui/app.js:1217–1223`; TinyNotes `ui/cm-editor.js:627–713`, `1188–1194`, `1243–1257`.

**Suggested fix:** Share TinyNotes' contextual list rules for continuing items, exiting empty items, indentation, and removing markers. Apply them only inside recognized lists and make each transformation one undoable edit.

### TT-09 · Medium · Markdown links expand abruptly during editing

**Surface:** Details containing named links.

**Experience:** A compact link such as `brief` expands into `[brief](https://example.com/brief)` when editing begins. Long URLs can shift following text by several lines and make the clicked location difficult to recover.

**Evidence:** `ui/details-links.js:12–32`, `63`; `ui/app.js:259–262`, `1123–1129`.

**Suggested fix:** Maintain an offset mapping between displayed labels and editable source, and preserve the clicked location and visible scroll anchor when revealing the URL.

---

## 2. Quick add and new subtasks

### TT-10 · High · Rapid consecutive entry can lose the beginning of the next task

**Surface:** Quick add and new subtasks.

**Experience:** Someone typing a list quickly can press Enter, immediately begin the next title, and find the first characters missing. Quick add remains read-only during persistence and, on My Desk, the subsequent refresh. Subtasks wait for the save and rebuild before opening the next editor.

**Evidence:** `ui/app.js:491–515`, `1338–1359`; `src/app.rs:511–515`, `592–598`, `624–635`.

**Suggested fix:** Snapshot the submitted title and immediately provide an editable next draft while serializing writes behind the scenes. Retain failed submissions separately so retrying cannot overwrite subsequent typing.

### TT-11 · Medium · Escape during a pending quick-add save can discard the draft

**Surface:** Quick add.

**Experience:** Pressing Escape immediately after Enter closes and clears the field even though the write is still pending. If the write fails, the error appears without the original text to retry. The quit-flush logic can also report success while that write remains unresolved.

**Evidence:** `ui/app.js:1309`, `1338–1352`, `1361–1369`, `1432–1437`.

**Reproduced:** With a delayed, rejected `add_task` call, Escape left the form hidden, the field empty, and `flushEdits()` reporting success before the rejection.

**Suggested fix:** Track the pending submission independently of the visible input. Await outstanding submissions during flush and preserve the submitted text until success is confirmed.

### TT-12 · Medium · Quick add has inconsistent focus and dismissal behavior

**Surface:** Quick add and new subtasks.

**Experience:** Enter on an empty quick-add field hides it without restoring focus or refreshing the empty state. Escape follows a different path. Clicking elsewhere during an in-flight save can leave an empty, unfocused entry row visible.

**Evidence:** `ui/app.js:494`, `522–523`, `673`, `1309`, `1355–1369`. The blur handler returns immediately when `savingNew` is set.

**Suggested fix:** Centralize draft dismissal, empty-state updates, and focus restoration. Remember whether the user left during a save and resolve that intent when the write completes.

### TT-13 · Medium · Multiline title paste looks different from what gets saved

**Surface:** Quick add, task titles, new subtasks, sticky titles.

**Experience:** Pasting multiple lines initially creates a tall, multiline title. Saving turns it into one line and collapses repeated whitespace. Pasting a checklist creates one flattened task.

**Evidence:** `ui/index.html:121–124`; `ui/app.js:483`, `1123–1129`; `src/store.rs:903–905`, `1281`, `1400`. TinyNotes normalizes title paste immediately in `ui/app.js:881`.

**Suggested fix:** Normalize pasted title text at insertion time using the same whitespace rules as storage, with one native undoable operation. Preserve multiline text in details.

### TT-14 · Medium · Long text is silently truncated at field limits

**Surface:** Titles, list names, written answers.

**Experience:** Typing or pasting into a title stops at 300 UTF-16 units without explanation. List names stop at 200 and question answers at 8,000. Characters represented by surrogate pairs, including many emoji, consume the available space faster than expected.

**Evidence:** `ui/index.html:99`, `123`, `173`, `198`; `ui/app.js:483`, `1127`; `ui/questions.js:73`; `src/store.rs:371–375`; `src/questions.rs:26–29`, `385`.

**Suggested fix:** Align frontend and backend length counting, and provide an unobtrusive warning when an insertion would exceed the limit. Avoid silently discarding the tail of pasted content.

---

## 3. IME, composition, and international typing

### TT-15 · High · Confirming an IME candidate can restart the details editor

**Surface:** Task details and sticky descriptions.

**Experience:** A Japanese, Chinese, or Korean user confirming a candidate with Enter or Space can trigger the surrounding edit control. The editor may save, restart, and move the caret to the end in the middle of composition.

**Evidence:** `ui/app.js:213–220`, `1113–1119`, `1217–1222`; `ui/index.html:263`. The textarea returns early for composition before calling `stopPropagation()`. Its parent `.body` remains a keyboard-activated edit button.

**Reproduced:** Both a simulated composing Enter and a Space carrying key code 229 reached the parent handler, prevented the default action, and invoked `startEdit()` again.

**Suggested fix:** Restrict the parent's activation handler to events originating on the parent itself. Ensure composing events cannot reach application-level activation handlers while preserving the IME's default behavior.

### TT-16 · Medium · Command search and list creation can intercept IME keys

**Surface:** All Commands search, sidebar list creation, floating list creation.

**Experience:** Enter can execute the highlighted command while confirming a candidate. Arrow keys can move the command selection instead of navigating candidates. Escape can dismiss a list draft while the user is cancelling composition.

**Evidence:** `ui/app.js:806–808`, `1534–1539`, `2034–2039`. TinyNotes shares the command-search issue in `ui/app.js:2357–2362`.

**Reproduced:** The command-search keydown handler executed its highlighted command when passed a composing Enter event.

**Suggested fix:** Apply a shared composition guard before interpreting command-navigation, activation, and cancellation keys. Include the existing key-code-229 compatibility check.

### TT-17 · Medium · Sync and window-level actions are unaware of active composition

**Surface:** Task editors, sticky notes, list fields, command search.

**Experience:** A remote edit arriving during composition can replace an unfinished candidate. Window-level handlers can also open Settings or close a sticky while the user is still composing.

**Evidence:** `ui/app.js:1198–1215`, `1432–1448`, `1799–1801`, `2041–2045`. No editor tracks `compositionstart` and `compositionend`; the sticky close handler runs during event capture.

**Suggested fix:** Track composition for each active editor and defer external text replacement and application actions until composition ends. Treat dead-key sequences and native text insertion as editor-owned events.

---

## 4. Synchronization, undo, and save correctness

### TT-18 · Medium · A remote change can collapse a selection in untouched text

**Surface:** Task details and sticky-note details.

**Experience:** When another window changes text above and below a selected passage, the selection can disappear and the caret can jump to the end even though the selected passage was untouched.

**Evidence:** `ui/app.js:1095–1104`, `1208–1214`. `diffOne()` represents all changes as one replacement. TinyNotes handles separate changed stretches in `ui/cm-editor.js:1318–1335`.

**Reproduced:** Changing `one\nmiddle\nend` to `ONE\nmiddle\nEND` mapped selection `[5, 9]` to `[14, 14]`.

**Suggested fix:** Map each selection endpoint through separate changed ranges. Preserve selection direction and the visible scroll anchor, following TinyNotes' multi-change approach.

### TT-19 · Medium · Remote updates and editor recreation break undo continuity

**Surface:** Task titles, details, subtasks, sticky notes.

**Experience:** Native undo works while the same textarea remains intact. After saving, clicking away, reopening, or receiving a programmatic text replacement, the user can lose the ability to undo their previous typing. Remote and local edits have no explicit history boundary.

**Evidence:** `ui/app.js:1123–1129`, `1159–1175`, `1212–1214`; `src/menu.rs:67–71`. TinyNotes explicitly maintains history and excludes remote edits at `ui/cm-editor.js:1240–1247`, `1328–1334`.

**Suggested fix:** Retain edit history per task and field across ordinary rerenders and saves. Group continuous typing naturally, keep paste and structural edits distinct, and exclude incoming synchronization changes from local undo.

### TT-20 · Medium · Long editing sessions remain unsaved until the editor closes

**Surface:** Task details, titles, sticky notes.

**Experience:** Someone can type a long description, pause for several minutes, and see no update in the other window. The draft exists only in the active editor until an explicit save, blur, or successful flush. An unexpected process exit can lose the entire session.

**Evidence:** `ui/app.js:1131–1132`, `1156–1175`, `1217–1223`, `1430–1448`. TinyNotes debounces title and body saves at `ui/app.js:870–877` and `ui/cm-editor.js:1345–1359`.

**Suggested fix:** Introduce debounced draft persistence or incremental saves that leave the editor mounted and preserve selection and history. Retain the current Escape-cancels behavior by keeping the original editing baseline.

### TT-21 · Low · An older asynchronous merge can arrive after a newer update

**Surface:** Concurrently edited task details.

**Experience:** Text removed or reverted in another window can briefly reappear in the local editor when an earlier merge finishes later. A subsequent save can create a confusing conflict.

**Evidence:** `ui/app.js:1198–1209`, `1268–1283`. Refresh requests have sequence protection, but `syncEditing()` has no equivalent merge revision check.

**Reproduced:** A delayed merge applied an older remote revision after a newer update had already restored the original text.

**Suggested fix:** Associate merges with a monotonically increasing revision and discard responses superseded by another external update or editing session.

### TT-22 · Low · Conflict resolution can fight keyboard focus

**Surface:** Title and details conflict controls.

**Experience:** Tabbing from a conflicted editor to Compare, Keep theirs, or Keep mine can immediately pull focus back into the textarea. In details, button key events can additionally bubble into the parent edit handler.

**Evidence:** `ui/app.js:1140–1153`, `1160`, `1223`; `ui/app.js:213–220`. Mouse presses receive special handling, but keyboard movement within the conflict UI does not.

**Suggested fix:** Treat the textarea and conflict bar as one focus region. Only attempt blur-save after focus leaves that region, and isolate conflict-control events from the surrounding edit trigger.

---

## 5. Sticky-note editing

### TT-23 · Medium · An empty sticky description has no stable editing target

**Surface:** Sticky notes without existing details.

**Experience:** The “Add details” target is hidden when the sticky is idle, then appears when the title enters edit mode. A folded description can similarly expand when the user only intended to edit the title, moving subtasks around.

**Evidence:** `ui/style.css:1066–1075`; `ui/app.js:261`, `268`, `1120–1122`; `ui/stickies.js:187–204`. The `.editing` class belongs to the entire task.

**Suggested fix:** Distinguish title editing from details editing in the row state. Keep a stable, discoverable description target and only unfold the description when that field is being edited.

### TT-24 · Low · Cancelling a new sticky leaves a “New task” behind

**Surface:** The + button on sticky notes.

**Experience:** Creating a sticky and pressing Escape without entering a title leaves a persisted task named “New task.” Quick add discards an equivalent unfinished draft.

**Evidence:** `src/app.rs:975–984`; `ui/stickies.js:304–321`; `ui/app.js:1159`, `1221`.

**Suggested fix:** Give newly created stickies a provisional draft state and commit them when the user accepts a title. Only discard a provisional task if it is still untouched and has received no other edits.

### TT-25 · Low · Hovering a stacked tab can cover an active editor

**Surface:** Stacked sticky notes.

**Experience:** Leaving the mouse over a background tab while typing can replace the visible front note with a preview after one second. Keyboard focus remains in the underlying editor, so the user may continue typing into content they cannot see.

**Evidence:** `ui/stickies.js:383–385`, `438–465`; `ui/style.css:607–608`.

**Suggested fix:** Suppress stack previews while an editor or question-answer field is active. Cancel an existing preview immediately when text input begins, without changing the note's layout.

---

## 6. Search, list creation, and rename

### TT-26 · Medium · Opening command search can end the edit it should return to

**Surface:** All Commands search.

**Experience:** Opening All Commands while editing blurs the original field. Its blur handler saves and rebuilds the row, so cancelling search can no longer restore the original editor, caret, or selection.

**Evidence:** `ui/app.js:1223`, `1366–1369`, `1513–1527`. The command palette records a DOM element and only restores it if that exact element remains connected.

**Suggested fix:** Preserve a logical return target containing the task, field, selection, and scroll position. Treat command search as a temporary focus transfer when the user dismisses it without executing a command.

### TT-27 · Medium · Equivalent list-name fields handle drafts differently

**Surface:** Sidebar New List, Move to List → New List, Rename List.

**Experience:** A nonempty sidebar draft remains visible on blur, a floating draft disappears when the user clicks or scrolls away, and rename uses an explicit modal confirmation. During rename, another edit made after submitting can also be lost because the field stays editable while the original value saves.

**Evidence:** `ui/app.js:797–823`, `941–952`, `986–998`, `1922–1949`, `2025–2033`, `2046`. TinyNotes' equivalent inline topic input commits on blur at `ui/app.js:1242–1270`.

**Suggested fix:** Use consistent draft retention, validation, and dismissal rules across the list-name fields. Freeze the submitted rename value during persistence or retain changes made after submission, then restore focus to the resulting list.

### TT-28 · Low · List names with repeated spaces can split into different lists

**Surface:** New list, list rename, task creation and moving.

**Experience:** Creating or renaming a list to `Client  Work` can preserve the two spaces in its name, while adding or moving a task normalizes the destination to `Client Work`. The task can appear under a second, nearly identical list.

**Evidence:** `src/store.rs:411–425`, `903–905`, `1164–1172`, `1215–1233`, `1284`, `1424–1431`.

**Suggested fix:** Use the same list-name normalization and identity rules for creation, rename, assignment, and lookup. Validate the normalized value before displaying a successful save.

---

## 7. Written answers and field configuration

### TT-29 · Low · Written answers lose editing state during refresh or close

**Surface:** Agent-question text and custom-answer fields.

**Experience:** Draft text is retained in memory across many refreshes, but rebuilding a question card can lose the selection, caret, native undo history, and manually resized height. Closing or switching a sticky can discard an unsubmitted written answer entirely.

**Evidence:** `ui/questions.js:3–14`, `26–30`, `50–51`, `72–75`; `ui/app.js:1231–1251`, `1432–1437`, `2066`; `ui/stickies.js:422–435`. The task editor's flush logic does not include question drafts.

**Suggested fix:** Preserve mounted answer controls when their question revision is unchanged. Persist unsent drafts separately from submitted answers, keyed by store, question, and revision, and restore their editing state on return.

---

## Additional cross-app consistency checks

These observations inform the findings above. They also identify areas where existing behavior is reasonable and should be preserved.

| Behavior | TinyTasks | TinyNotes | Recommendation |
|---|---|---|---|
| Title paste | Multiline until save | Whitespace normalized on paste | Align with TinyNotes. |
| Body editing | Native textarea | CodeMirror | Share contextual text-editing behavior without requiring identical editor implementations. |
| Save timing | Explicit completion and blur | Approximately 700ms debounce plus blur | Preserve drafts while editing and align save feedback. |
| Remote synchronization | Single replacement range | Multiple changed ranges, excluded from history | Adopt the more precise mapping. |
| List continuation | Ordinary textarea behavior | Contextual Enter, Tab, Backspace and checklist conversion | Share the applicable rules. |
| Autocomplete | No text suggestions | Wikilink and slash-command suggestions | Keep note-specific suggestions in TinyNotes. |
| Autopair | No custom pairing | No explicit general-purpose bracket-pair extension in the editor configuration | No demonstrated pairing regression. |
| Native undo | Available through standard editing controls | Explicit editor history | Preserve native undo for simple fields and improve continuity across updates. |
| Rich paste | Native plain-text insertion | Text editor with additional table and image handling | Keep titles plain text and define clear details-paste behavior. |
| Search | Command filtering | Command filtering, note search and find | Compare the command fields directly. |
| List/topic creation | Several dismissal rules | Inline commit on blur | Establish predictable draft handling. |

### Paste behavior

TinyTasks has export support for formatted clipboard content, but its editable fields have no corresponding inbound paste handlers.

| Clipboard content | Current result | Recommended behavior |
|---|---|---|
| Plain text | Native insertion | Preserve native insertion and undo. |
| Rich text | Plain-text clipboard representation | Keep titles plain. Preserve useful textual structure and link destinations in details. |
| Multiline text | Accepted in title editors and flattened on save | Normalize at insertion in titles. Preserve newlines in details. |
| Images | No application-level image insertion or feedback | Provide unobtrusive feedback for image-only paste when unsupported. |
| Plain URLs | Editable text, then link chips in details | Preserve the exact destination through editing and display. |
| Named Markdown links | Raw source in edit mode, labels and chips in display mode | Maintain caret mapping and stable layout. |

**Evidence:** `ui/clipboard.js:1–7`, `ui/details-links.js:4–34`, `ui/app.js:259–262`, `1123–1132`; TinyNotes `ui/app.js:881`, `2025–2029`, `ui/cm-editor.js:1263–1278`.

### Spellcheck, autocorrect, capitalization, and autocomplete

Only the command-search input explicitly sets `spellcheck="false"`. Other editable TinyTasks fields generally leave spelling and correction behavior to WebView defaults. None explicitly configures `autocorrect` or `autocapitalize`.

| Field | Recommended spellcheck | Autocorrect and capitalization | Autocomplete |
|---|---|---|---|
| Task and subtask titles | On | Respect the user's system preferences | Off |
| Task details and sticky descriptions | On | Respect system preferences without altering technical text automatically | Off |
| Written answers | On | Respect system preferences | Off |
| List names | Off | Off | Off |
| Command search | Off | Off | Off |

TinyNotes explicitly enables spellcheck for its title and note body and disables it for search and raw Markdown. TinyTasks should make equivalent choices explicit to reduce platform-dependent surprises.

**Evidence:** `ui/index.html:99`, `121–124`, `171–174`, `198`, `237`; `ui/app.js:483`, `1123–1129`; `ui/questions.js:73`; TinyNotes `ui/index.html:124`, `135`, `144`, `207`, `ui/cm-editor.js:1281`.

### Settings and Welcome

Neither window contains a user-editable text field in this checkout. The MCP configuration is a focusable `<pre>` with a copy action. Assistant controls are dynamically generated checkboxes.

**Evidence:** `ui/settings.html:29–41`, `89–94`; `ui/welcome.html:38–40`; `ui/assistants.js:8–20`; `ui/theme-cards.js:10`.

I found no text-entry regression to report for these windows.

### Existing behavior worth preserving

- Quick add and new subtasks already check `isComposing` and key code 229 before saving.
- Ordinary task edits remain mounted during unrelated task updates.
- Failed title and details saves retain the editable draft.
- Concurrent changes to different lines can be merged, and overlapping edits receive a conflict UI.
- Standard native Undo, Redo, Cut, Copy, and Paste menu items exist.
- The timestamp hover treatment retains its space through `visibility: hidden`.
- Normal typing does not invoke the Rust backend on every keystroke.

**Evidence:** `ui/app.js:518–522`, `593`, `1177–1189`, `1198–1215`, `1361–1365`; `src/menu.rs:67–71`; `ui/style.css:927–935`.

### Verification gaps for the release

The existing smoke tests cover growing entry fields, failed-save recovery, basic synchronization, and a simulated composing Enter in quick add. They leave several important paths untested.

A release verification pass should include native Windows and macOS text entry, Japanese/Chinese/Korean composition, dead keys, rapid consecutive submissions under delayed saves, selection mapping across multiple remote edits, repeated undo and redo, and rendered geometry before and after hover and focus. It should also check sticky folding while editing and question-answer continuity across window changes.

**Existing coverage:** `scripts/ui-smoke.cjs:280–301`, `514–522`, `872–900`; `scripts/sync-smoke.cjs:141–166`; `scripts/usability-interactions.cjs:87–111`.

---

## Ranked top 10

| Rank | ID | Severity | Fix first |
|---:|---|---|---|
| 1 | **TT-01** | High | Put the caret where the user clicked. |
| 2 | **TT-02** | High | Keep title rows and metadata in place when editing begins. |
| 3 | **TT-03** | High | Match description layout between display and editing. |
| 4 | **TT-10** | High | Accept the next task immediately after Enter, even during a slow save. |
| 5 | **TT-04** | High | Preserve keyboard focus through saves, cancellation, and switching fields. |
| 6 | **TT-15** | High | Prevent IME confirmation from restarting the details editor. |
| 7 | **TT-05** | High | Let users select title text without dragging the task. |
| 8 | **TT-18** | Medium | Preserve the caret and selection across multiple remote changes. |
| 9 | **TT-19** | Medium | Maintain local undo and redo across saves and synchronization. |
| 10 | **TT-06** | Medium | Keep hover controls clear of editable text without shifting layout. |