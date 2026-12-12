// Sticky notes: the strip's tools, rolling up, stacks, and copying tasks as rich text.
// Ported from TinyNotes (ui/app.js, "sticky note", "stacks" and "copy as rich text"), with a task
// where TinyNotes has a note. A task's "path" on the Rust side is its id as text.
//
// Loaded after app.js and shares its globals (noteId, tasks, invoke, notice, startEdit, ...).
// No keyboard shortcuts are added here.

const STICKY = { WIDTH: 220, HEIGHT: 220, MIN: 140, STRIP: 28, TAB: 30 };
const stickyParams = new URLSearchParams(location.search);
let stickyStack = [];   // tasks stacked behind the front one, furthest first (ids as text)
let stickyOpenHeight = 0;
const myLabel = window.__TAURI__.webviewWindow?.getCurrentWebviewWindow?.().label || (noteId != null ? "" : "main");

/** Every task, with its subtasks, for copying, strip titles and previews. */
async function allTasks() {
  return noteId == null ? tasks : await invoke("list");
}
const kidsOf = (all, id) => all.filter(t => t.parent_id === id).sort((a, b) => a.position - b.position || a.id - b.id);

// ---- copy as rich text ----
// Copy puts the whole task (title, details, subtasks) on the clipboard as formatted text for
// OneNote, Word or mail, with Markdown beside it for plain-text places.

async function copyTasks(ids, message) {
  if (editingId != null && !await finishEditing?.(true)) return false;
  try {
    const all = await allTasks();
    const items = ids.map(id => all.find(t => t.id === Number(id))).filter(Boolean).map(t => TinyClipboard.task(t, kidsOf(all, t.id)));
    if (!items.length) { notice("Nothing to copy."); return false; }
    const { html, text } = TinyClipboard.join(items);
    await invoke("copy_rich", { html, text });
    if (message) notice(message);
    return true;
  } catch (err) { notice(`Couldn't copy: ${err}`); return false; }
}

/** Copy All Sticky Notes: every open sticky note in reading order, each under its title. */
async function copyAllStickies() {
  let ids = [];
  try { ids = await invoke("sticky_paths"); } catch (err) { notice(String(err)); return; }
  if (!ids.length) { notice("No sticky notes are open."); return; }
  await copyTasks(ids, ids.length === 1 ? "1 sticky note copied." : `${ids.length} sticky notes copied, each under its title.`);
}

// ---- the main window's Stickies view ----
// Lists every task open as a sticky note, stacked and hidden ones included, while any is open.
let stickyIds = new Set();
// Hidden from the menu, the tray or right-clicking Stickies; remembered across restarts.
let stickiesHidden = false;
async function loadStickyIds() {
  try { stickyIds = new Set((await invoke("open_sticky_notes")).map(Number).filter(Number.isInteger)); } catch { stickyIds = new Set(); }
  try { stickiesHidden = await invoke("stickies_hidden"); } catch { stickiesHidden = false; }
}
async function setStickiesVisible(visible) {
  closeFloating();
  try { await invoke("set_stickies_visible", { visible }); }
  catch (err) { notice(`Couldn't ${visible ? "show" : "hide"} sticky notes: ${err}`); }
}
// Right-click Stickies in the sidebar: one item to hide or show every sticky note.
function openStickiesMenu(anchor, e) {
  const menu = $("stickies-menu");
  menu.querySelector("button").textContent = stickiesHidden ? "Show sticky notes" : "Hide sticky notes";
  place(menu, anchor);
  if (e) {
    menu.style.right = "auto";
    menu.style.left = `${Math.max(8, Math.min(innerWidth - menu.offsetWidth - 8, e.clientX))}px`;
    menu.style.top = `${Math.max(8, Math.min(innerHeight - menu.offsetHeight - 8, e.clientY))}px`;
  }
  menu.querySelector("button").focus({ preventScroll: true });
}
if (noteId == null) $("stickies-menu").onclick = e => { if (e.target.closest("button")) setStickiesVisible(stickiesHidden); };
if (noteId == null) {
  loadStickyIds().then(() => render());
  listen("stickies-changed", async () => {
    await loadStickyIds();
    if (view === "stickies" && !stickyIds.size && selectedChat == null) selectView("all");
    else render();
  });
}

// ---- the sticky note window ----
if (noteId != null) {
  const handle = $("note-handle");
  handle.addEventListener("pointerdown", e => {
    if (e.button !== 0 || e.target.closest("button, input, textarea, .check, #note-complete") || atCorner(e)) return;
    // A press and drag moves it, and letting go over another sticky note stacks them.
    e.preventDefault();
    dragSticky(e);
  });
  // A double-click on the strip rolls the note up to its title, and back.
  handle.addEventListener("dblclick", e => { if (!e.target.closest("button, .check, #note-complete")) toggleRolledUp(); });
  $("new-sticky").onclick = newSticky;
  // The ⋯ on the strip: a row of colors, like Windows Sticky Notes (see app.js).
  const closeColors = () => { $("sticky-menu").hidden = true; $("sticky-color")?.setAttribute("aria-expanded", "false"); };
  $("sticky-color").onclick = e => {
    e.stopPropagation();
    const menu = $("sticky-menu");
    if (!menu.hidden) return closeColors();
    closeFloating();
    markSwatches(menu, tasks.find(t => t.id === noteId)?.color);
    menu.hidden = false;
    const r = $("sticky-color").getBoundingClientRect();
    menu.style.right = "auto";
    menu.style.left = `${Math.max(4, Math.min(r.right - menu.offsetWidth, innerWidth - menu.offsetWidth - 4))}px`;
    menu.style.top = `${r.bottom + 2}px`;
    $("sticky-color").setAttribute("aria-expanded", "true");
    menu.querySelector('[aria-checked="true"]')?.focus();
  };
  document.addEventListener("pointerdown", e => { if (!$("sticky-menu").hidden && !e.target.closest?.("#sticky-menu, #sticky-color")) closeColors(); });
  document.addEventListener("keydown", e => { if (e.key === "Escape" && !$("sticky-menu").hidden) { closeColors(); $("sticky-color")?.focus(); } });
  $("copy-sticky").onclick = async () => {
    if (!await copyTasks([noteId])) return;
    // Copy is in the strip's ⋯: it says Copied for a moment, then the menu closes.
    const b = $("copy-sticky"), label = b.querySelector("span");
    b.classList.add("done");
    label.textContent = "Copied";
    clearTimeout(b.timer);
    b.timer = setTimeout(() => { closeColors(); b.classList.remove("done"); label.textContent = "Copy task"; }, 700);
  };
  // Double-click the bottom-right corner: back to the default size.
  $("size-reset").hidden = false;
  // Double-click any corner (the corners of the page, where resizing starts).
  addEventListener("dblclick", e => {
    if (!atCorner(e)) return;
    e.preventDefault(); e.stopPropagation();
    resetStickySize();
  }, true);
  // On Windows the corner you grab is outside the page, so the app passes its double-click on.
  listen("size-reset", e => { if (e.payload === myLabel) resetStickySize(); });
  addEventListener("resize", () => fitSticky());
  // app.js may have drawn the task before this file loaded.
  queueMicrotask(() => fitSticky());
  document.fonts?.ready.then(() => fitSticky());
  // Right-click a strip (the front note's or one behind) to unstack that task, copy the stack,
  // or unstack all of it. The menu opens above the strips.
  for (const el of [handle, $("stack-tabs")]) el.addEventListener("contextmenu", e => {
    if (!stickyStack.length) return;
    e.preventDefault();
    closeFloating();
    const menu = $("stack-menu");
    menu.dataset.id = e.target.closest(".stack-tab")?.dataset.id || String(noteId);
    menu.hidden = false;
    menu.style.right = "auto";
    menu.style.left = `${Math.max(4, Math.min(e.clientX, innerWidth - menu.offsetWidth - 4))}px`;
    menu.style.top = `${Math.max(4, Math.min(e.clientY, innerHeight - menu.offsetHeight - 4))}px`;
    menu.querySelector("button").focus();
  });
  $("stack-menu").onclick = e => {
    const b = e.target.closest("button");
    if (!b) return;
    $("stack-menu").hidden = true;
    if (b.dataset.action === "unstack") unstackTask($("stack-menu").dataset.id);
    if (b.dataset.action === "copy-stack") copyTasks([...stickyStack, String(noteId)], "Stack copied.");
    if (b.dataset.action === "unstack-all") unstackAll();
  };
  document.addEventListener("pointerdown", e => { if (!e.target.closest("#stack-menu")) $("stack-menu").hidden = true; });
  document.addEventListener("keydown", e => { if (e.key === "Escape") $("stack-menu").hidden = true; });
  listen("stack-hover", e => document.body.classList.toggle("stack-target", !!e.payload && e.payload === myLabel));
  listen("stack-changed", e => { if (e.payload === myLabel) loadStack(true); });
  if (stickyParams.has("swap")) $("main").classList.add("stack-swap");
  if (stickyParams.has("fresh")) editFreshTitle();
  // Keep the address plain, so a reload doesn't replay the slide or the title edit.
  if (stickyParams.has("swap") || stickyParams.has("fresh") || stickyParams.has("collapsed")) history.replaceState(null, "", `?task=${noteId}`);
  loadStack(false);
}

// ---- little stickies: fitting a task into a small square ----
// The sticky shows the title, the details, links and subtasks while they fit. When they don't,
// links fold into a chip, details into one line, and the last subtasks into "+N more". Resizing
// the window shows more or less; "+N more" or the links chip grows it to fit everything.

/** A list's tint: 0 keeps the theme's sticky color, 1 to 5 mix in a color. Tasks without a list keep it. */
function stickyTint(chat) {
  if (!chat) return 0;
  let h = 0;
  for (const c of chat) h = (h * 31 + c.codePointAt(0)) >>> 0;
  return h % 6;
}

/** A task's own sticky color as a CSS value, for its strip and preview inside someone else's stack. */
function stickyTone(t) {
  if (t?.color) return `var(--sticky-${t.color})`;
  const tint = stickyTint(t?.chat);
  return tint ? `color-mix(in srgb, var(--theme-note-bg) var(--tint-mix), var(--tint-${tint}))` : "var(--theme-note-bg)";
}

function fitSticky() {
  if (noteId == null || editingId != null) return;
  const body = document.body, root = document.querySelector(".note-root");
  const t = tasks.find(x => x.id === noteId);
  let chips = $("sticky-chips");
  if (!chips) { chips = Object.assign(document.createElement("div"), { id: "sticky-chips" }); body.append(chips); }
  if (!root || !t) { chips.replaceChildren(); return; }
  // A picked color wins over the list's tint.
  const tint = t.color ? 0 : stickyTint(t.chat);
  if (tint) body.dataset.tint = tint; else delete body.dataset.tint;
  if (t.color) body.dataset.color = t.color; else delete body.dataset.color;
  const kids = childrenOf(t.id);
  if (kids.length && !t.details) root.querySelector(":scope > .details .body")?.classList.add("placeholder");

  // Start unfolded, then fold step by step until the task fits above the chips.
  body.classList.remove("fold-links", "fold-details");
  $("sticky-more")?.remove();
  const subs = [...root.querySelectorAll(":scope > .details .subtask")];
  for (const s of subs) s.classList.remove("folded");
  const links = root.querySelector(":scope > .details .detail-links");
  const hasLinks = !!links && !links.hidden && links.childElementCount > 0;
  // The bottom of the note is the task's row, rearranged: list, agent, due date and time on the
  // left, priority on the right. They are the row's own controls, so they click the same way.
  const line = root.querySelector(":scope > .line");
  // (Moved here once per drawing of the row; a refit keeps them.)
  const sub = line.querySelector(".sub"), prio = line.querySelector(".row-status > .prio");
  if (sub || prio) chips.replaceChildren(...[sub, prio].filter(Boolean));

  if (body.classList.contains("collapsed")) return;
  const limit = () => (chips.childElementCount ? chips.getBoundingClientRect().top : innerHeight) - 6;
  const bottom = () => root.getBoundingClientRect().bottom;
  if (bottom() > limit() && hasLinks) body.classList.add("fold-links");
  if (bottom() > limit()) body.classList.add("fold-details");
  const text = root.querySelector(":scope > .details .body:not(.placeholder)");
  const folded = body.classList.contains("fold-links") || (!!text && text.scrollHeight > text.clientHeight + 1);
  const list = root.querySelector(":scope > .details .subtask-list");
  const place = el => { if (list && subs.length) list.after(el); else root.querySelector(":scope > .details .details-pad")?.append(el); };
  if (bottom() <= limit() && !folded) {
    // Grown by "+N more": "Show less" takes it back to the default size.
    if (stickyGrown && innerHeight > STICKY.HEIGHT + stickyStack.length * STICKY.TAB + 4) {
      const less = Object.assign(document.createElement("button"), { id: "sticky-more", type: "button", textContent: "Show less" });
      less.title = "Back to the default size";
      less.onclick = e => { e.stopPropagation(); resetStickySize(); };
      place(less);
    }
    return;
  }
  const more = Object.assign(document.createElement("button"), { id: "sticky-more", type: "button", textContent: "More" });
  more.title = "Make the sticky note big enough to show everything";
  more.onclick = e => { e.stopPropagation(); growSticky(); };
  place(more);
  let hidden = 0;
  for (const s of subs.slice().reverse()) {
    if (bottom() <= limit()) break;
    s.classList.add("folded");
    hidden++;
    more.textContent = `+${hidden} more`;
  }
}

/** Back to the default sticky note size (double-click the corner, or "Show less"). */
function resetStickySize() {
  stickyGrown = false;
  if (document.body.classList.contains("collapsed")) return;
  const extra = stickyStack.length * STICKY.TAB;
  invoke("collapse_note", { collapsed: false, height: STICKY.HEIGHT + extra, min: STICKY.MIN + extra, width: STICKY.WIDTH }).catch(() => {});
}

/** Grows the window until the whole task shows (up to most of the screen). */
let stickyGrown = false;
function growSticky() {
  stickyGrown = true;
  const body = document.body, root = document.querySelector(".note-root");
  if (!root) return;
  body.classList.remove("fold-links", "fold-details");
  for (const s of root.querySelectorAll(".subtask.folded")) s.classList.remove("folded");
  $("sticky-more")?.remove();
  const chips = $("sticky-chips");
  const limit = (chips?.childElementCount ? chips.getBoundingClientRect().top : innerHeight) - 6;
  const need = Math.ceil(root.getBoundingClientRect().bottom - limit);
  if (need <= 0) { fitSticky(); return; }
  const height = Math.min(innerHeight + need + 4, Math.max(600, Math.round(screen.availHeight * 0.8)));
  invoke("collapse_note", { collapsed: false, height, min: STICKY.MIN + stickyStack.length * STICKY.TAB }).catch(() => {});
}

/** Moves the sticky window with the pointer (our own drag, so dropping on another note can stack). */
function dragSticky(e) {
  const el = e.currentTarget, x0 = e.screenX, y0 = e.screenY;
  el.setPointerCapture(e.pointerId);
  let frame = 0, last = null;
  const started = invoke("drag_start").catch(() => {});
  const move = ev => {
    last = { dx: ev.screenX - x0, dy: ev.screenY - y0 };
    if (frame) return;
    frame = requestAnimationFrame(() => { frame = 0; const d = last; started.then(() => invoke("drag_to", d)).catch(() => {}); });
  };
  const up = async () => {
    el.removeEventListener("pointermove", move);
    el.removeEventListener("pointerup", up);
    el.removeEventListener("pointercancel", up);
    cancelAnimationFrame(frame);
    const d = last;
    try {
      await started;
      if (d) await invoke("drag_to", d);
      // Dropped on another note, this window closes and its task joins that stack. Save what's
      // being typed first; if it can't be saved, the note is only moved, with the text kept.
      let stack = true;
      if (editingId != null && await invoke("drag_has_target")) stack = await finishEditing(true);
      await invoke("drag_end", { stack });
    } catch {}
  };
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", up);
  el.addEventListener("pointercancel", up);
}

/** The + on a sticky note: a new task in the same list, as a sticky note beside this one. */
async function newSticky() {
  if (editingId != null && !await finishEditing?.(true)) return;
  const task = tasks.find(t => t.id === noteId);
  try { await invoke("new_sticky", { chat: task?.chat ?? null }); } catch (err) { notice(String(err)); }
}

/** A sticky note made with +: its title is ready to type over. */
async function editFreshTitle() {
  for (let i = 0; i < 60; i++) {
    const li = document.querySelector(`.task[data-task-id="${noteId}"]`), t = tasks.find(t => t.id === noteId);
    if (li && t) {
      await startEdit(li, t, "title");
      li.querySelector(".edit-title")?.select();
      return;
    }
    await new Promise(r => setTimeout(r, 50));
  }
}

// ---- rolling up ----
// Rolling up keeps only the strip, with the task's title in it, like a rolled-up window; opening
// it again brings back the height it had. Stacked strips stay.
function setHandleTitle() {
  $("handle-title").textContent = tasks.find(t => t.id === noteId)?.title || "";
}
function toggleRolledUp(force) {
  const rolled = document.body.classList.contains("collapsed");
  const collapse = force ?? !rolled;
  if (collapse === rolled) return;
  if (collapse) stickyOpenHeight = window.innerHeight;
  setHandleTitle();
  document.body.classList.toggle("collapsed", collapse);
  const extra = stickyStack.length * STICKY.TAB;
  invoke("collapse_note", collapse
    ? { collapsed: true, height: STICKY.STRIP + extra, openHeight: stickyOpenHeight }
    : { collapsed: false, height: stickyOpenHeight || STICKY.HEIGHT + extra, min: STICKY.MIN + extra }).catch(() => {});
}

// ---- stacks ----
// Several tasks in one sticky window. The tasks behind the front one show as title strips above
// it, furthest first. Click a strip to bring that task forward (the page reloads on it and slides
// in); drag any strip to move the whole stack. There is no drag-out.
async function loadStack(changed) {
  if (noteId == null) return;
  let s = null;
  try { s = await invoke("stack_state"); } catch {}
  const before = stickyStack.length;
  stickyStack = (s?.behind || []).map(String);
  if (!changed && s?.open_height) {
    // Reloaded with another task in front while rolled up: the window is already a strip.
    stickyOpenHeight = s.open_height;
    document.body.classList.add("collapsed");
    setTimeout(setHandleTitle, 300);
  } else if (!changed && stickyParams.has("collapsed")) {
    // Rolled up when the app quit: it comes back rolled up.
    toggleRolledUp(true);
    setTimeout(setHandleTitle, 300);
  }
  if (changed && stickyStack.length !== before) fitStack(before);
  // Another task came to the front (dropped on this one, or this one left the stack).
  if (changed && s?.front && Number(s.front) !== noteId) { showFront(`index.html?task=${Number(s.front)}&swap=1`); return; }
  await renderStack();
  // A restored stack's window already has room for its strips; it only needs its minimum size.
  if (!changed && stickyStack.length && !document.body.classList.contains("collapsed")) fitStack(stickyStack.length);
}

async function renderStack() {
  const all = stickyStack.length ? await allTasks().catch(() => []) : [];
  const box = $("stack-tabs");
  box.replaceChildren(...stickyStack.map((id, i) => {
    const b = document.createElement("button");
    b.className = "stack-tab";
    b.dataset.id = id;
    b.textContent = all.find(t => t.id === Number(id))?.title || "Task";
    b.title = "Click to bring to front. Right-click to unstack.";
    b.style.zIndex = String(i + 1);
    // Each task keeps its own color in a stack.
    b.style.setProperty("--tab-bg", stickyTone(all.find(t => t.id === Number(id))));
    b.addEventListener("pointerdown", tabDown);
    b.addEventListener("mouseenter", () => previewSoon(id));
    b.addEventListener("mouseleave", endPreview);
    return b;
  }));
  box.hidden = !stickyStack.length;
  document.body.classList.toggle("stacked", !!stickyStack.length);
  document.body.style.setProperty("--stack-h", stickyStack.length * STICKY.TAB + "px");
}

/** The window grows or shrinks by one strip per task added to or taken from the stack. */
function fitStack(before) {
  const delta = (stickyStack.length - before) * STICKY.TAB, extra = stickyStack.length * STICKY.TAB;
  if (document.body.classList.contains("collapsed")) {
    stickyOpenHeight = (stickyOpenHeight || STICKY.HEIGHT) + delta;
    invoke("collapse_note", { collapsed: true, height: STICKY.STRIP + extra, openHeight: stickyOpenHeight }).catch(() => {});
  } else {
    invoke("collapse_note", { collapsed: false, height: window.innerHeight + delta, min: STICKY.MIN + extra }).catch(() => {});
  }
}

/** A strip: a click brings that task forward; a drag moves the whole stack, like the front strip. */
/** Whether a pointer event is on one of the window's corners (within 10px of both edges). */
function atCorner(e) {
  const n = 10;
  return (e.clientX <= n || e.clientX >= innerWidth - n) && (e.clientY <= n || e.clientY >= innerHeight - n);
}

function tabDown(e) {
  // A corner is for double-clicking back to the default size, not for picking a task.
  if (e.button !== 0 || atCorner(e)) return;
  const tab = e.currentTarget, id = tab.dataset.id, x0 = e.screenX, y0 = e.screenY;
  let moved = false;
  const move = ev => { if (!moved && Math.hypot(ev.screenX - x0, ev.screenY - y0) > 4) { moved = true; endPreview(); } };
  tab.addEventListener("pointermove", move);
  tab.addEventListener("pointerup", () => { tab.removeEventListener("pointermove", move); if (!moved) bringForward(id); }, { once: true });
  dragSticky(e);
}

/** Reloads on another task once what's being typed here is saved (or cancelled), never before. */
async function showFront(url) {
  if (editingId != null && !await finishEditing?.(true)) {
    afterEditing.push(() => location.replace(url));
    return;
  }
  location.replace(url);
}

async function bringForward(id) {
  endPreview();
  if (editingId != null && !await finishEditing?.(true)) return;
  try { await invoke("stack_front", { path: String(id) }); } catch { return; }
  location.replace(`index.html?task=${Number(id)}&swap=1`);
}

// Resting on a title for a second shows that task in place of the front one.
let previewTimer = 0, previewFor = "";
function previewSoon(id) {
  clearTimeout(previewTimer);
  if (document.body.classList.contains("collapsed")) return;
  previewTimer = setTimeout(() => showPreview(id), 1000);
}
async function showPreview(id) {
  previewFor = id;
  const all = await allTasks().catch(() => []);
  const t = all.find(t => t.id === Number(id));
  if (previewFor !== id || !t) return;
  const p = $("stack-preview");
  p.style.setProperty("--tab-bg", stickyTone(t));
  p.querySelector("h2").textContent = t.title;
  const kids = kidsOf(all, t.id);
  p.querySelector(".preview-body").innerHTML = TinyClipboard.detailsHtml(t.details) +
    (kids.length ? `<ul class="preview-subtasks">${kids.map(k => `<li${k.done_at != null ? ' class="done"' : ""}></li>`).join("")}</ul>` : "");
  p.querySelectorAll(".preview-subtasks li").forEach((li, i) => { li.textContent = kids[i].title; });
  p.hidden = false;
  requestAnimationFrame(() => p.classList.add("show"));
}
function endPreview() {
  clearTimeout(previewTimer);
  previewFor = "";
  const p = $("stack-preview");
  p.classList.remove("show");
  setTimeout(() => { if (!previewFor) p.hidden = true; }, 180);
}

async function unstackTask(id) {
  if (editingId != null && !await finishEditing?.(true)) return;
  const all = await allTasks().catch(() => []);
  const title = all.find(t => t.id === Number(id))?.title || "Task";
  try { await invoke("unstack", { path: String(id), title, x: null, y: null }); } catch (err) { notice(String(err)); }
  await loadStack(true);
}

async function unstackAll() {
  if (editingId != null && !await finishEditing?.(true)) return;
  const all = await allTasks().catch(() => []);
  for (const id of [...stickyStack]) {
    const title = all.find(t => t.id === Number(id))?.title || "Task";
    try { await invoke("unstack", { path: String(id), title, x: null, y: null }); } catch {}
  }
  await loadStack(true);
}
