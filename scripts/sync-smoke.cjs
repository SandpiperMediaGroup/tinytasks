// Every open view of a task stays current and no edit is lost between windows: a sticky note
// and the main window showing the same task take each other's saves right away, even while a
// title or details box is open, keeping the caret and anything typed. Changes to different lines
// are put together; changes to the same lines show a bar to keep one version or compare them, and
// nothing is saved over the other version meanwhile (not on blur, closing the note or quitting).
// Both pages share one backend (this script stands in for the app: it holds the tasks, checks
// and merges edits like app.rs, and tells every window that the tasks changed).
// Run with Playwright installed: node scripts/sync-smoke.cjs
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || 'playwright');

const url = pathToFileURL(path.join(__dirname, '..', 'ui', 'index.html')).href;

/** Like merge.rs: line by line; changes that touch the same or neighboring lines clash (null). */
function merge3(base, mine, theirs) {
  if (mine === base || theirs === mine) return theirs;
  if (theirs === base) return mine;
  const split = s => s.match(/[^\n]*\n|[^\n]+$/g) || [];
  const B = split(base);
  const hunks = other => {
    const O = split(other), n = B.length, m = O.length;
    const L = Array.from({ length: n + 1 }, () => new Int32Array(m + 1));
    for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) L[i][j] = B[i] === O[j] ? L[i + 1][j + 1] + 1 : Math.max(L[i + 1][j], L[i][j + 1]);
    const out = [];
    let i = 0, j = 0, cur = null;
    const flush = () => { if (cur) { out.push(cur); cur = null; } };
    while (i < n || j < m) {
      if (i < n && j < m && B[i] === O[j]) { flush(); i++; j++; }
      else if (j < m && (i >= n || L[i][j + 1] >= L[i + 1][j])) { cur = cur || { from: i, to: i, lines: [] }; cur.lines.push(O[j]); j++; }
      else { cur = cur || { from: i, to: i, lines: [] }; cur.to = ++i; }
    }
    flush();
    return out;
  };
  const hm = hunks(mine), ht = hunks(theirs);
  for (const x of hm) for (const y of ht) if (x.from <= y.to && y.from <= x.to) return null;
  const all = [...hm, ...ht].sort((x, y) => x.from - y.from);
  let out = '', at = 0;
  for (const h of all) { out += B.slice(at, h.from).join('') + h.lines.join(''); at = h.to; }
  return out + B.slice(at).join('');
}

const now = Date.now() / 1000;
const task = (id, uid, title, details, position) => ({ id, uid, title, details, agent: '', chat: 'Launch', priority: null, due: null, created_at: now, done_at: null, mydesk: false, link: '', parent_id: null, position, manual_order: null, ordered: false });
const backend = { tasks: [
  task(1, 'u-1', 'Plan the launch', 'Draft the brief.\nThen review.', 0),
  task(2, 'u-2', 'Write the email', 'Short and warm.', 1),
] };

function installMock() {
  const listeners = {};
  const params = new URLSearchParams(location.search);
  window.testState = { calls: [], fire: (event, payload) => listeners[event]?.({ payload }) };
  window.__TAURI__ = {
    webviewWindow: { getCurrentWebviewWindow: () => ({ label: params.get('task') ? `note-${params.get('task')}` : 'main' }) },
    event: { listen: async (event, cb) => { listeners[event] = cb; } },
    core: { invoke: async (cmd, a = {}) => {
      testState.calls.push({ cmd, a: structuredClone(a) });
      switch (cmd) {
        case 'list': case 'list_note': case 'edit_task': case 'merge_text': {
          const r = await window.__backend(cmd, a);
          if (r && r.__error) throw r.__error;
          return r;
        }
        case 'list_chats': return ['Launch'];
        case 'get_desk': return { date: '2026-12-11', work_start: '09:00', work_end: '17:00', items: [], proposal: null, proposal_error: null };
        case 'location': return { short: 'This computer' };
        case 'stack_state': return { front: params.get('task'), behind: [], open_height: null };
        case 'flush_done': testState.flushed = (testState.flushed || []).concat({ id: a.id, ok: a.ok }); return null;
        case 'quit_flushed': testState.quitSaved = a.saved; return null;
        case 'open_sticky_notes': return ['1'];
        case 'sticky_paths': return ['1'];
        case 'get_task_questions': return { store_uuid: 'x', questions: [] };
        case 'check_for_updates': return { update_available: false };
        default: return null;
      }
    } },
  };
}

(async () => {
  const browser = await chromium.launch({ headless: true, executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE });
  const errors = [];
  const pages = [];
  const changed = async () => { for (const pg of pages) await pg.evaluate(() => testState.fire('tasks-changed')).catch(() => {}); };
  const call = async (cmd, a) => {
    const copy = () => structuredClone(backend.tasks);
    if (cmd === 'list') return copy();
    if (cmd === 'list_note') return copy().filter(t => t.id === a.id || t.parent_id === a.id);
    if (cmd === 'merge_text') return merge3(a.base, a.mine, a.theirs);
    if (cmd === 'edit_task') {
      // Like app.rs edit_task.
      const t = backend.tasks.find(t => t.id === a.id);
      if (!t) return { __error: 'That task is gone.' };
      if (a.expectedUid != null && t.uid !== a.expectedUid) return { __error: 'This task was replaced in the list file while you were editing.' };
      const field = 'title' in a ? 'title' : 'details';
      let value = a[field];
      if ('expected' in a && t[field] !== a.expected) {
        const m = a.expectedUid != null && t.uid ? merge3(a.expected, value, t[field]) : null;
        if (m == null) return { __error: 'Changed somewhere else while you were editing.' };
        value = m;
      }
      t[field] = value;
      await changed();
      return copy();
    }
  };
  const open = async (query, size) => {
    const page = await browser.newPage({ viewport: size });
    page.on('pageerror', e => errors.push(String(e)));
    await page.exposeFunction('__backend', call);
    await page.addInitScript(installMock);
    await page.goto(url + query);
    pages.push(page);
    return page;
  };
  // An edit made "elsewhere" (an agent, another computer): straight into the backend.
  const elsewhere = async (id, field, value) => { backend.tasks.find(t => t.id === id)[field] = value; await changed(); };
  const details = () => backend.tasks[0].details;

  try {
    const main = await open('', { width: 1100, height: 760 });
    const sticky = await open('?task=1', { width: 260, height: 300 });
    await main.locator('.task[data-task-id="1"]').first().waitFor();
    await sticky.locator('.task').first().waitFor();
    const box = () => sticky.locator('.edit-details');
    const openDetails = async () => { await sticky.locator('.task .body').first().focus(); await sticky.keyboard.press('Enter'); await box().waitFor(); };

    // 1. A title saved in the main window shows on the sticky note, and the other way.
    await main.locator('.task[data-task-id="1"] .title-text').first().click();
    await main.locator('.edit-title').fill('Plan the big launch');
    await main.locator('.edit-title').press('Enter');
    await sticky.waitForFunction(() => document.querySelector('.task .title-text')?.textContent === 'Plan the big launch', null, { timeout: 3000 });
    await sticky.locator('.task .title-text').first().click();
    await sticky.locator('.edit-title').fill('Plan the launch party');
    await sticky.locator('.edit-title').press('Enter');
    await main.waitForFunction(() => document.querySelector('.task[data-task-id="1"] .title-text')?.textContent === 'Plan the launch party', null, { timeout: 3000 });

    // 2. With the sticky note's details box open (the caret left in it), details saved in the
    // main window come into the box, and the caret stays where it was.
    await openDetails();
    await sticky.evaluate(() => document.querySelector('.edit-details').setSelectionRange(3, 3));
    await elsewhere(1, 'details', 'Draft the brief.\nThen review.\nBook the room.');
    await sticky.waitForFunction(() => document.querySelector('.edit-details')?.value.includes('Book the room.'), null, { timeout: 3000 });
    assert.deepEqual(await sticky.evaluate(() => { const b = document.querySelector('.edit-details'); return [b.selectionStart, b.selectionEnd]; }), [3, 3]);

    // 3. Typing on one line isn't lost when another line changes elsewhere: both are kept.
    await sticky.evaluate(() => { const b = document.querySelector('.edit-details'); b.setSelectionRange(b.value.length, b.value.length); });
    await sticky.keyboard.type(' Big one.');
    await elsewhere(1, 'details', 'Draft the brief carefully.\nThen review.\nBook the room.');
    await sticky.waitForFunction(() => document.querySelector('.edit-details')?.value.includes('carefully'), null, { timeout: 3000 });
    assert.equal(await box().inputValue(), 'Draft the brief carefully.\nThen review.\nBook the room. Big one.');
    await box().press('ControlOrMeta+Enter');
    await box().waitFor({ state: 'detached' });
    assert.equal(details(), 'Draft the brief carefully.\nThen review.\nBook the room. Big one.');

    // 4. Saving after something else changed another line meanwhile (no event yet) merges too.
    await openDetails();
    await sticky.evaluate(() => { const b = document.querySelector('.edit-details'); b.setSelectionRange(0, 0); });
    await sticky.keyboard.type('First: ');
    backend.tasks[0].details += '\nSend invites.'; // no event
    await box().press('ControlOrMeta+Enter');
    await box().waitFor({ state: 'detached' });
    assert.equal(details(), 'First: Draft the brief carefully.\nThen review.\nBook the room. Big one.\nSend invites.');

    // 5. Both changing the same line: the typing stays, the bar shows, and nothing saves over the
    // other version on blur, on closing the note (flush request) or on quitting.
    await openDetails();
    await box().fill('Mine.');
    await elsewhere(1, 'details', 'Theirs.');
    await sticky.waitForSelector('.edit-conflict:not([hidden])', { timeout: 3000 });
    assert.equal(await box().inputValue(), 'Mine.', 'the typing is kept');
    await sticky.evaluate(() => document.querySelector('.edit-details').blur());
    await sticky.waitForTimeout(200);
    await sticky.evaluate(() => testState.fire('flush-request', 4));
    await sticky.waitForFunction(() => testState.flushed?.some(f => f.id === 4));
    assert.deepEqual(await sticky.evaluate(() => testState.flushed.find(f => f.id === 4)), { id: 4, ok: false }, 'closing the note is told it isn’t saved');
    await sticky.evaluate(() => testState.fire('flush-before-quit'));
    await sticky.waitForFunction(() => testState.quitSaved === false);
    assert.equal(details(), 'Theirs.', 'nothing replaced without asking');
    assert.equal(await box().inputValue(), 'Mine.');
    // Compare shows the other version; Keep mine saves this one on purpose.
    await sticky.click('.edit-conflict [data-act="compare"]');
    assert.equal(await sticky.textContent('.edit-compare'), 'Theirs.');
    await sticky.click('.edit-conflict [data-act="mine"]');
    await box().waitFor({ state: 'detached' });
    assert.equal(details(), 'Mine.');

    // 6. Keep theirs: the box closes on the other version, nothing of this one is saved.
    await openDetails();
    await box().fill('Mine again.');
    await elsewhere(1, 'details', 'Theirs again.');
    await sticky.waitForSelector('.edit-conflict:not([hidden])', { timeout: 3000 });
    await sticky.click('.edit-conflict [data-act="theirs"]');
    await box().waitFor({ state: 'detached' });
    assert.equal(details(), 'Theirs again.');
    await sticky.waitForFunction(() => document.querySelector('.task .body')?.textContent.includes('Theirs again.'));

    // 7. The list file replaced so number 1 is another task now: the edit isn't saved into it.
    await openDetails();
    await box().fill('Meant for the launch task.');
    backend.tasks[0] = task(1, 'u-other', 'Water the plants', 'Every Monday.', 0);
    await box().press('ControlOrMeta+Enter');
    await sticky.waitForFunction(() => /replaced in the list file/.test(document.querySelector('#notice')?.innerText || ''));
    assert.equal(details(), 'Every Monday.', 'the other task is untouched');
    assert.equal(await box().inputValue(), 'Meant for the launch task.', 'the typing is kept');
    await box().press('Escape');
    backend.tasks[0] = task(1, 'u-1', 'Plan the launch party', 'Theirs again.', 0);
    await changed();

    // 8. A box left open with nothing typed, in a window that isn't in front: a change to another
    // task leaves it open; a change to its own task closes it, so the whole task shows the change.
    await sticky.waitForFunction(() => document.querySelector('.task .title-text')?.textContent === 'Plan the launch party');
    await openDetails();
    await sticky.evaluate(() => { document.hasFocus = () => false; });
    await elsewhere(2, 'title', 'Write the long email');
    await sticky.waitForTimeout(300);
    assert.equal(await box().count(), 1, 'another task changing leaves the box open');
    await elsewhere(1, 'title', 'Launch it');
    await sticky.waitForFunction(() => !document.querySelector('.edit-details') && document.querySelector('.task .title-text')?.textContent === 'Launch it', null, { timeout: 3000 });

    assert.deepEqual(errors, []);
    console.log('sync smoke: ok');
  } finally {
    await browser.close();
  }
})().catch(err => { console.error(err); process.exit(1); });
