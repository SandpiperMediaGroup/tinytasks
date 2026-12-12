// Every open view of a task stays current: a sticky note and the main window showing the same
// task take each other's saves right away, even while a title or details box is open, keeping
// the caret and anything typed. Both pages share one mocked task list; each save is passed on
// to every window as the app does (`tasks-changed`).
// Run with Playwright installed: node scripts/sync-smoke.cjs
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || 'playwright');

const url = pathToFileURL(path.join(__dirname, '..', 'ui', 'index.html')).href;

function installMock() {
  const now = Date.now() / 1000;
  const tasks = [
    { id: 1, title: 'Plan the launch', details: 'Draft the brief.\nThen review.', agent: '', chat: 'Launch', priority: null, due: null, created_at: now, done_at: null, mydesk: false, link: '', parent_id: null, position: 0 },
    { id: 2, title: 'Write the email', details: 'Short and warm.', agent: '', chat: 'Launch', priority: null, due: null, created_at: now, done_at: null, mydesk: false, link: '', parent_id: null, position: 1 },
  ];
  const listeners = {};
  const params = new URLSearchParams(location.search);
  window.testState = { tasks, calls: [], fire: (event, payload) => listeners[event]?.({ payload }) };
  window.__TAURI__ = {
    webviewWindow: { getCurrentWebviewWindow: () => ({ label: params.get('task') ? `note-${params.get('task')}` : 'main' }) },
    event: { listen: async (event, cb) => { listeners[event] = cb; } },
    core: { invoke: async (cmd, a = {}) => {
      testState.calls.push({ cmd, a: structuredClone(a) });
      switch (cmd) {
        case 'list': return structuredClone(tasks);
        case 'list_note': return structuredClone(tasks.filter(t => t.id === a.id || t.parent_id === a.id));
        case 'list_chats': return ['Launch'];
        case 'get_desk': return { date: '2026-12-11', work_start: '09:00', work_end: '17:00', items: [], proposal: null, proposal_error: null };
        case 'location': return { short: 'This computer' };
        case 'stack_state': return { front: params.get('task'), behind: [], open_height: null };
        case 'edit_task': {
          const t = tasks.find(t => t.id === a.id);
          // Like store.rs: the text it started from must still be there.
          for (const field of ['title', 'details']) if (field in a && 'expected' in a && t[field] !== a.expected) throw 'Changed somewhere else while you were editing';
          for (const field of ['title', 'details']) if (field in a) t[field] = a[field];
          await window.__saved?.(structuredClone(t));
          return structuredClone(tasks);
        }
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
  // The app tells every window, the one that saved included, that the tasks changed.
  const saved = async task => {
    for (const pg of pages) {
      await pg.evaluate(task => {
        const i = testState.tasks.findIndex(t => t.id === task.id);
        testState.tasks[i] = task;
        testState.fire('tasks-changed');
      }, task).catch(() => {});
    }
  };
  const open = async (query, size) => {
    const page = await browser.newPage({ viewport: size });
    page.on('pageerror', e => errors.push(String(e)));
    await page.exposeFunction('__saved', saved);
    await page.addInitScript(installMock);
    await page.goto(url + query);
    pages.push(page);
    return page;
  };
  try {
    const main = await open('', { width: 1100, height: 760 });
    const sticky = await open('?task=1', { width: 260, height: 260 });
    await main.locator('.task[data-task-id="1"]').first().waitFor();
    await sticky.locator('.task').first().waitFor();
    const mainTitle = () => main.locator('.task[data-task-id="1"] .title-text').first().textContent();
    const stickyTitle = () => sticky.locator('.task .title-text').first().textContent();

    // 1. A title saved in the main window shows on the sticky note.
    await main.locator('.task[data-task-id="1"] .title-text').first().click();
    await main.locator('.edit-title').fill('Plan the big launch');
    await main.locator('.edit-title').press('Enter');
    await sticky.waitForFunction(() => document.querySelector('.task .title-text')?.textContent === 'Plan the big launch', null, { timeout: 3000 });

    // 2. And the other way.
    await sticky.locator('.task .title-text').first().click();
    await sticky.locator('.edit-title').fill('Plan the launch party');
    await sticky.locator('.edit-title').press('Enter');
    await main.waitForFunction(() => document.querySelector('.task[data-task-id="1"] .title-text')?.textContent === 'Plan the launch party', null, { timeout: 3000 });
    assert.equal(await mainTitle(), await stickyTitle());

    // 3. With the sticky note's details box open (the caret left in it), details saved in the
    // main window come into the box, and the caret stays where it was.
    await sticky.locator('.task .body').first().click();
    await sticky.evaluate(() => { const b = document.querySelector('.edit-details'); b.setSelectionRange(3, 3); });
    await main.evaluate(() => window.__TAURI__.core.invoke('edit_task', { id: 1, details: 'Draft the brief.\nThen review.\nBook the room.', expected: 'Draft the brief.\nThen review.' }));
    await sticky.waitForFunction(() => document.querySelector('.edit-details')?.value.includes('Book the room.'), null, { timeout: 3000 });
    assert.deepEqual(await sticky.evaluate(() => { const b = document.querySelector('.edit-details'); return [b.selectionStart, b.selectionEnd]; }), [3, 3]);

    // 4. Typing in that box isn't lost: a change elsewhere in the details is merged in, and
    // saving keeps both.
    await sticky.keyboard.type('NEW ');
    await main.evaluate(() => window.__TAURI__.core.invoke('edit_task', { id: 1, details: 'Draft the brief.\nThen review.\nBook the room.\nSend invites.', expected: 'Draft the brief.\nThen review.\nBook the room.' }));
    await sticky.waitForFunction(() => document.querySelector('.edit-details')?.value.includes('Send invites.'), null, { timeout: 3000 });
    assert.equal(await sticky.locator('.edit-details').inputValue(), 'DraNEW ft the brief.\nThen review.\nBook the room.\nSend invites.');
    await sticky.locator('.edit-details').press('ControlOrMeta+Enter');
    await sticky.waitForSelector('.edit-details', { state: 'detached' });
    assert.equal(await main.evaluate(() => testState.tasks[0].details), 'DraNEW ft the brief.\nThen review.\nBook the room.\nSend invites.');

    // 5. Both changing the same words: the typing stays and saving says the other version changed.
    await sticky.locator('.task .body').first().click();
    await sticky.locator('.edit-details').fill('Mine.');
    await main.evaluate(() => window.__TAURI__.core.invoke('edit_task', { id: 1, details: 'Theirs.', expected: 'DraNEW ft the brief.\nThen review.\nBook the room.\nSend invites.' }));
    await sticky.waitForTimeout(400);
    assert.equal(await sticky.locator('.edit-details').inputValue(), 'Mine.', 'the typing is kept');
    await sticky.locator('.edit-details').press('ControlOrMeta+Enter');
    await sticky.waitForFunction(() => /changed somewhere else/.test(document.querySelector('#notice')?.innerText || ''));
    assert.equal(await main.evaluate(() => testState.tasks[0].details), 'Theirs.', 'nothing replaced without asking');

    // 6. A box left open with nothing typed, in a window that isn't in front, closes when the
    // task changes elsewhere, so the whole sticky note shows the change.
    await sticky.locator('.edit-details').press('Escape');
    await sticky.locator('.task .body').first().focus();
    await sticky.keyboard.press('Enter');
    await sticky.locator('.edit-details').waitFor();
    await sticky.evaluate(() => { document.hasFocus = () => false; });
    await main.evaluate(() => window.__TAURI__.core.invoke('edit_task', { id: 1, title: 'Launch it', expected: 'Plan the launch party' }));
    await sticky.waitForFunction(() => !document.querySelector('.edit-details') && document.querySelector('.task .title-text')?.textContent === 'Launch it', null, { timeout: 3000 });

    assert.deepEqual(errors, []);
    console.log('sync smoke: ok');
  } finally {
    await browser.close();
  }
})().catch(err => { console.error(err); process.exit(1); });
