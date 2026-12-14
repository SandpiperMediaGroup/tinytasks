// Sticky notes: the strip (+, copy, close), fitting a task into a little square, rich copy, rolling up, stacks and the
// main window's Stickies view. Run with Playwright installed: node scripts/stickies-smoke.cjs
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || 'playwright');

const url = pathToFileURL(path.join(__dirname, '..', 'ui', 'index.html')).href;

function installMock() {
  const now = Date.now() / 1000;
  const tasks = [
    { id: 1, title: 'Plan the launch', details: 'Draft the [brief](https://example.com/brief).\nThen review.', agent: '', chat: 'Launch', priority: null, due: null, created_at: now, done_at: null, mydesk: false, link: '', parent_id: null, position: 0 },
    { id: 2, title: 'Write the email', details: 'Short and warm.', agent: '', chat: 'Launch', priority: null, due: null, created_at: now, done_at: null, mydesk: false, link: '', parent_id: null, position: 0 },
    { id: 3, title: 'Book the room', details: '', agent: '', chat: '', priority: null, due: null, created_at: now, done_at: null, mydesk: false, link: '', parent_id: null, position: 0 },
    { id: 4, title: 'Pick a date', details: '', agent: '', chat: 'Launch', priority: null, due: null, created_at: now, done_at: now, mydesk: false, link: '', parent_id: 1, position: 0 },
    { id: 5, title: 'Invite the team', details: '', agent: '', chat: 'Launch', priority: null, due: null, created_at: now, done_at: null, mydesk: false, link: '', parent_id: 1, position: 1 },
    { id: 6, title: 'Order the range hood', details: '30 inch, stainless. Ask about install and venting through the [back wall](https://example.com/spec).', agent: '', chat: 'Kitchen', priority: 1, due: new Date().toLocaleDateString('en-CA'), created_at: now, done_at: null, mydesk: false, link: '', parent_id: null, position: 1 },
    ...['Confirm cabinet width', 'Get two quotes', 'Pick a vent kit', 'Schedule the install', 'Patch the wall', 'Clean up'].map((title, i) =>
      ({ id: 10 + i, title, details: '', agent: '', chat: 'Kitchen', priority: null, due: null, created_at: now, done_at: i < 2 ? now : null, mydesk: false, link: '', parent_id: 6, position: i })),
  ];
  const listeners = {};
  const params = new URLSearchParams(location.search);
  window.testState = { tasks, calls: [], behind: params.get('task') === '1' && params.has('stacked') ? ['2', '3'] : [], openStickies: ['1', '2'],
    fire: (event, payload) => listeners[event]?.({ payload }) };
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
        case 'stack_state': return { front: testState.front ?? params.get('task'), behind: [...testState.behind], open_height: null };
        case 'drag_has_target': return !!testState.dropTarget;
        case 'edit_task': {
          if (testState.failSave) throw 'File unavailable';
          const t = tasks.find(t => t.id === a.id);
          for (const field of ['title', 'details']) if (field in a) t[field] = a[field];
          return structuredClone(tasks);
        }
        case 'open_sticky_notes': return [...testState.openStickies];
        case 'sticky_paths': return ['2', '1'];
        case 'stickies_hidden': return !!testState.stickiesHidden;
        case 'set_stickies_visible': testState.stickiesHidden = !a.visible; setTimeout(() => testState.fire('stickies-changed')); return null;
        case 'set_color': tasks.find(t => t.id === a.id).color = a.color; return structuredClone(tasks);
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
  try {
    const context = await browser.newContext({ viewport: { width: 220, height: 220 } });
    await context.addInitScript(installMock);

    // ---- one sticky note ----
    const note = await context.newPage();
    note.on('pageerror', e => errors.push(e.message));
    await note.goto(`${url}?task=1`);
    await note.locator('.task').first().waitFor();
    for (const id of ['#new-sticky', '#sticky-color', '#close-note']) assert.equal(await note.locator(id).isVisible(), true, `${id} shows on the strip`);
    assert.equal(await note.locator('#note-handle #copy-sticky').count(), 0, 'copy is in the ⋯, not on the strip');
    const [plus, copy, close] = await Promise.all(['#new-sticky', '#sticky-color', '#close-note'].map(id => note.locator(id).boundingBox()));
    assert.ok(plus.x < 80, '+ sits at the left, beside the check');
    assert.ok(copy.x < close.x && close.x + close.width <= 220, 'copy, then close, at the right');
    assert.equal(await note.locator('#app-mark').count(), 0, 'no app mark: the small size says TinyTasks');
    assert.equal(await note.evaluate(() => document.body.dataset.tint), String((() => { let h = 0; for (const c of 'Launch') h = (h * 31 + c.codePointAt(0)) >>> 0; return h % 6; })() || undefined), 'tinted by its list');
    assert.equal(await note.locator('#note-handle').evaluate(el => getComputedStyle(el).borderTopLeftRadius), '0px', 'the strip is square');
    assert.equal(await note.locator('#note-handle[title], #note-handle [title]').count(), 0, 'no tooltips on the strip');
    const root = note.locator('.note-root');
    for (const [selector, offset, expected] of [['.title-text', 6, 6], ['.body', 12, 13]]) {
      const text = root.locator(selector).first();
      const before = await root.boundingBox();
      const point = await text.evaluate((el, offset) => {
        const range = document.createRange();
        range.setStart(el.firstChild, offset);
        range.collapse(true);
        const r = range.getBoundingClientRect();
        return [r.x, r.y + r.height / 2];
      }, offset);
      await note.mouse.click(...point);
      const edit = note.locator('textarea:focus');
      assert.equal(await edit.evaluate(el => el.selectionStart), expected);
      assert.deepEqual(await root.boundingBox(), before);
      if (selector === '.title-text') {
        await edit.evaluate(el => {
          const clipboardData = new DataTransfer();
          clipboardData.setData('text/plain','new\r\n name');
          el.select();
          el.dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }));
        });
        assert.equal(await edit.inputValue(), 'new name');
      } else {
        assert.equal(await edit.evaluate(el => el.dispatchEvent(new KeyboardEvent('keydown', {key:'Enter', isComposing:true, bubbles:true, cancelable:true}))), true);
      }
      await note.keyboard.press('Escape');
      assert.equal(await text.evaluate(el => document.activeElement === el), true);
      assert.deepEqual(await root.boundingBox(), before);
    }

    await note.locator('#new-sticky').click();
    const made = await note.evaluate(() => testState.calls.find(c => c.cmd === 'new_sticky'));
    assert.deepEqual(made.a, { chat: 'Launch' }, '+ makes a task in the same list');

    await note.locator('#sticky-color').click();
    await note.locator('#copy-sticky').click();
    await note.waitForSelector('#copy-sticky.done');
    assert.equal(await note.locator('#copy-sticky span').textContent(), 'Copied');
    await note.waitForFunction(() => document.querySelector('#sticky-menu').hidden);
    const copied = await note.evaluate(() => testState.calls.find(c => c.cmd === 'copy_rich').a);
    assert.match(copied.html, /^<h2>Plan the launch<\/h2><p>Draft the <a href="https:\/\/example.com\/brief">brief<\/a>.<br>Then review.<\/p>/);
    assert.match(copied.html, /<s>☑ Pick a date<\/s>.*☐ Invite the team/);
    assert.equal(copied.text, '## Plan the launch\n\nDraft the [brief](https://example.com/brief).\nThen review.\n\n- [x] Pick a date\n- [ ] Invite the team\n');

    // Double-click the strip: rolled up to its title, and back.
    await note.locator('#note-handle').dblclick({ position: { x: 150, y: 10 } });
    assert.equal(await note.evaluate(() => document.body.classList.contains('collapsed')), true);
    assert.equal(await note.locator('#handle-title').textContent(), 'Plan the launch');
    assert.deepEqual(await note.evaluate(() => testState.calls.filter(c => c.cmd === 'collapse_note').pop().a), { collapsed: true, height: 28, openHeight: 220 });
    assert.equal(await note.locator('#main').isVisible(), false, 'only the strip shows');
    await note.locator('#note-handle').dblclick({ position: { x: 150, y: 10 } });
    assert.equal(await note.evaluate(() => document.body.classList.contains('collapsed')), false);
    assert.deepEqual(await note.evaluate(() => testState.calls.filter(c => c.cmd === 'collapse_note').pop().a), { collapsed: false, height: 220, min: 140 });

    // The corner: back to the default size.
    await note.locator('#size-reset').dblclick();
    assert.deepEqual(await note.evaluate(() => testState.calls.filter(c => c.cmd === 'collapse_note').pop().a), { collapsed: false, height: 220, min: 140, width: 220 });
    // Any corner does it, the top ones too (not rolling the note up).
    await note.evaluate(() => { testState.calls.length = 0; });
    const vp = note.viewportSize();
    await note.mouse.dblclick(vp.width - 3, 3);
    assert.deepEqual(await note.evaluate(() => testState.calls.filter(c => c.cmd === 'collapse_note').map(c => c.a)), [{ collapsed: false, height: 220, min: 140, width: 220 }], 'the top-right corner resets the size');
    await note.mouse.dblclick(3, vp.height - 3);
    assert.equal(await note.evaluate(() => testState.calls.filter(c => c.cmd === 'collapse_note').length), 2, 'the bottom-left corner too');
    // On Windows the app passes on a double-click on the corner's resize border.
    await note.evaluate(() => { testState.calls.length = 0; testState.fire('size-reset', 'note-1'); testState.fire('size-reset', 'note-2'); });
    assert.deepEqual(await note.evaluate(() => testState.calls.filter(c => c.cmd === 'collapse_note').map(c => c.a)), [{ collapsed: false, height: 220, min: 140, width: 220 }], 'only the double-clicked note resets');

    // A press on the strip starts the app's own drag (so a drop can stack).
    await note.locator('#note-handle').click({ position: { x: 150, y: 10 } });
    assert.ok(await note.evaluate(() => testState.calls.some(c => c.cmd === 'drag_start')));
    assert.equal(await note.locator('#stack-tabs').isHidden(), true, 'no strips without a stack');

    // Dropping a note on another while typing saves first; if that fails, it's only moved.
    const editTitle = async text => {
      await note.locator('.task .title-text').first().click();
      await note.locator('.edit-title').fill(text);
    };
    await note.evaluate(() => { testState.calls = []; testState.dropTarget = 'note-2'; testState.failSave = true; });
    await editTitle('Typed, then dropped');
    await note.locator('#note-handle').click({ position: { x: 150, y: 10 } });
    await note.waitForFunction(() => testState.calls.some(c => c.cmd === 'drag_end'));
    assert.deepEqual(await note.evaluate(() => testState.calls.find(c => c.cmd === 'drag_end').a), { stack: false }, 'not stacked when the text could not be saved');
    assert.equal(await note.locator('.edit-title').inputValue(), 'Typed, then dropped', 'the text is kept');
    await note.evaluate(() => { testState.calls = []; testState.failSave = false; });
    await note.locator('#note-handle').click({ position: { x: 150, y: 10 } });
    await note.waitForFunction(() => testState.calls.some(c => c.cmd === 'drag_end'));
    const order = await note.evaluate(() => testState.calls.map(c => c.cmd));
    assert.ok(order.indexOf('edit_task') >= 0 && order.indexOf('edit_task') < order.indexOf('drag_end'), `saved before stacking: ${order}`);
    assert.deepEqual(await note.evaluate(() => testState.calls.find(c => c.cmd === 'drag_end').a), { stack: true });
    assert.equal(await note.evaluate(() => testState.tasks[0].title), 'Typed, then dropped');
    await note.evaluate(() => { testState.dropTarget = null; });

    // Another note dropped onto this one: it reloads on that task only after the edit here is saved.
    await note.evaluate(() => { testState.failSave = true; });
    await editTitle('Typed while another note lands');
    await note.evaluate(() => { testState.front = '2'; testState.fire('stack-changed', 'note-1'); });
    await note.waitForFunction(() => /Couldn't save/.test(document.querySelector('#notice').innerText));
    assert.match(note.url(), /task=1/, 'no reload while the text is unsaved');
    assert.equal(await note.locator('.edit-title').inputValue(), 'Typed while another note lands');
    await note.evaluate(() => { testState.failSave = false; });
    await note.locator('.edit-title').press('Enter');
    await note.waitForURL(/task=2/);

    // ---- a busy task in a little square ----
    const busy = await context.newPage();
    busy.on('pageerror', e => errors.push(e.message));
    await busy.goto(`${url}?task=6`);
    await busy.locator('#sticky-chips .sub').waitFor();
    assert.equal(await busy.locator('#sticky-chips .chat').textContent(), 'Kitchen', 'the bottom is the row: list,');
    assert.equal(await busy.locator('#sticky-chips .due').innerText(), 'Today', 'due date,');
    assert.equal(await busy.locator('#sticky-chips .prio').textContent(), 'P1', 'and priority');
    assert.equal(await busy.locator('#sticky-chips .time-sub').isVisible(), false, 'but not the added time');
    assert.equal(await busy.locator('.subtask-count:visible').count(), 0, 'no subtask count: the strip check shows progress');
    // They are the row's own controls.
    await busy.locator('#sticky-chips .prio').click();
    assert.equal(await busy.locator('#prio-menu').isVisible(), true);
    await busy.keyboard.press('Escape');
    await busy.evaluate(() => window.dispatchEvent(new Event('resize')));
    assert.equal(await busy.locator('#sticky-chips .due').count(), 1, 'a refit keeps them');
    assert.equal(await busy.evaluate(() => document.body.classList.contains('fold-links') && document.body.classList.contains('fold-details')), true, 'links and details fold first');
    const folded = busy.locator('.note-root');
    const foldedBounds = await folded.boundingBox();
    for (const selector of ['.title-text', '.body']) {
      await folded.locator(selector).first().click();
      await busy.locator('textarea:focus').waitFor();
      assert.deepEqual(await folded.boundingBox(), foldedBounds, 'editing leaves folded rows in place');
      await busy.keyboard.press('Escape');
      assert.deepEqual(await folded.boundingBox(), foldedBounds);
    }
    const more = await busy.locator('#sticky-more').textContent();
    const shown = await busy.locator('.note-root .subtask:not(.folded)').count();
    assert.ok(shown >= 2, `some subtasks still show (${shown})`);
    assert.equal(more, `+${6 - shown} more`);
    const fits = await busy.evaluate(() => document.querySelector('.note-root').getBoundingClientRect().bottom <= document.querySelector('#sticky-chips').getBoundingClientRect().top);
    assert.ok(fits, 'nothing runs under the chips');
    await busy.locator('#sticky-more').click();
    const grow = await busy.evaluate(() => testState.calls.filter(c => c.cmd === 'collapse_note').pop()?.a);
    assert.ok(grow && grow.height > 220 && grow.collapsed === false, `"+N more" grows the window: ${JSON.stringify(grow)}`);
    // A bigger window shows everything; a smaller one folds again.
    await busy.setViewportSize({ width: 220, height: grow.height });
    await busy.waitForFunction(() => document.querySelector('#sticky-more')?.textContent === 'Show less');
    assert.equal(await busy.locator('.note-root .subtask.folded').count(), 0);
    assert.equal(await busy.locator('.note-root > .details .detail-links').first().isVisible(), true, 'links show when there is room');
    // Grown: "Show less" takes it back to the default size.
    await busy.locator('#sticky-more').click();
    assert.deepEqual(await busy.evaluate(() => testState.calls.filter(c => c.cmd === 'collapse_note').pop().a), { collapsed: false, height: 220, min: 140, width: 220 }, 'Show less goes back to the default size');
    await busy.setViewportSize({ width: 220, height: 220 });
    await busy.waitForFunction(() => /more$/.test(document.querySelector('#sticky-more')?.textContent || ''));

    // ---- a stack ----
    const stack = await context.newPage();
    stack.on('pageerror', e => errors.push(e.message));
    await stack.setViewportSize({ width: 340, height: 360 });
    await stack.goto(`${url}?task=1&stacked=1`);
    await stack.locator('.stack-tab').nth(1).waitFor();
    assert.deepEqual(await stack.locator('.stack-tab').allTextContents(), ['Write the email', 'Book the room'], 'every title shows, furthest first');
    assert.ok(await stack.locator('#handle-title').isVisible(), 'the front task shows its title in its strip');
    assert.notEqual((await stack.locator('#handle-title').textContent()).trim(), '', 'the front strip has a title');
    assert.deepEqual(await stack.evaluate(() => testState.calls.filter(c => c.cmd === 'collapse_note').pop().a), { collapsed: false, height: 360, min: 200 }, 'a restored stack keeps its size, with a taller minimum');
    const [tab, strip] = [await stack.locator('.stack-tab').last().boundingBox(), await stack.locator('#note-handle').boundingBox()];
    assert.ok(tab.y + tab.height <= strip.y + 9, 'strips sit above the front note');
    assert.equal(await stack.locator('.stack-tab').first().evaluate(el => getComputedStyle(el).borderTopLeftRadius), '0px', 'strips are square');
    assert.equal(await stack.locator('.stack-tab[title]').count(), 0);

    // Resting on a title for a second previews that task.
    await stack.locator('.stack-tab').first().hover();
    await stack.waitForSelector('#stack-preview.show', { timeout: 3000 });
    assert.equal(await stack.locator('#stack-preview h2').textContent(), 'Write the email');
    await stack.mouse.move(170, 340);
    await stack.waitForSelector('#stack-preview', { state: 'hidden' });

    // Right-click a strip: Unstack, Copy stack, Unstack all, opening above the strips.
    await stack.locator('.stack-tab').first().click({ button: 'right' });
    assert.equal(await stack.locator('#stack-menu').isVisible(), true);
    assert.equal(await stack.locator('#stack-menu').evaluate(el => Number(getComputedStyle(el).zIndex) > 100), true);
    await stack.locator('#stack-menu [data-action="copy-stack"]').click();
    await stack.waitForFunction(() => testState.calls.some(c => c.cmd === 'copy_rich'));
    assert.match(await stack.evaluate(() => testState.calls.find(c => c.cmd === 'copy_rich').a.html), /^<h2>Write the email<\/h2>.*<h2>Book the room<\/h2>.*<h2>Plan the launch<\/h2>/, 'a stack copies top to bottom');
    await stack.locator('.stack-tab').first().click({ button: 'right' });
    await stack.locator('#stack-menu [data-action="unstack"]').click();
    assert.deepEqual(await stack.evaluate(() => testState.calls.find(c => c.cmd === 'unstack').a), { path: '2', title: 'Write the email', x: null, y: null });

    // A click on a strip brings that task forward; the window then shows it and slides it in.
    await stack.locator('.stack-tab').last().click();
    await stack.waitForURL(/task=3/);
    await stack.locator('.task').first().waitFor();
    assert.equal(await stack.locator('.title-text').first().textContent(), 'Book the room');
    const emptyNote = stack.locator('.note-root');
    await stack.locator('#main').evaluate(el => Promise.all(el.getAnimations().map(a => a.finished)));
    const emptyBounds = await emptyNote.boundingBox();
    await emptyNote.locator('.title-text').click();
    assert.deepEqual(await emptyNote.boundingBox(), emptyBounds, 'editing a title does not move empty details');
    await emptyNote.locator('.body').click();
    await emptyNote.locator('.edit-details').waitFor();
    assert.deepEqual(await emptyNote.boundingBox(), emptyBounds);
    await stack.keyboard.press('Escape');
    assert.equal(new URL(stack.url()).search, '?task=3', 'the address drops the slide flag');

    // ---- the main window ----
    const main = await context.newPage();
    main.on('pageerror', e => errors.push(e.message));
    await main.setViewportSize({ width: 900, height: 600 });
    await main.goto(url);
    await main.evaluate(() => localStorage.setItem('sidebar', '1'));
    await main.reload();
    await main.locator('#primary-nav button').first().waitFor();
    await main.waitForFunction(() => [...document.querySelectorAll('#primary-nav .nav-label')].some(el => el.textContent === 'Stickies'));
    const nav = await main.locator('#primary-nav .nav-label').allTextContents();
    assert.deepEqual(nav, ['My Desk', 'Today', 'Upcoming', 'All', 'Stickies', 'Completed'], 'Stickies shows under All while sticky notes are open');
    await main.locator('#primary-nav button', { hasText: 'Stickies' }).click();
    assert.deepEqual(await main.locator('#open > section > ul > .task > .line .title-text').allTextContents(), ['Plan the launch', 'Write the email']);
    // Right-click Stickies to hide every sticky note; an eye shows they're hidden and brings them back.
    const stickiesRow = main.locator('#primary-nav button', { hasText: 'Stickies' });
    assert.equal(await main.locator('.stickies-eye').count(), 0);
    await stickiesRow.click({ button: 'right' });
    assert.equal(await main.locator('#stickies-menu').isVisible(), true);
    assert.equal(await main.locator('#sidebar-menu').isVisible(), false, 'not the list menu');
    assert.equal(await main.locator('#stickies-menu button').textContent(), 'Hide sticky notes');
    await main.locator('#stickies-menu button').click();
    await main.locator('#primary-nav .stickies-eye').waitFor();
    assert.equal(await main.evaluate(() => testState.stickiesHidden), true);
    await main.screenshot({ path: path.join(__dirname, '..', 'artifacts', 'stickies-hidden.png') });
    await stickiesRow.click({ button: 'right' });
    assert.equal(await main.locator('#stickies-menu button').textContent(), 'Show sticky notes');
    await main.keyboard.press('Escape');
    await main.locator('.stickies-eye').click();
    await main.waitForFunction(() => !document.querySelector('.stickies-eye'));
    assert.equal(await main.evaluate(() => testState.stickiesHidden), false);
    assert.equal(await main.locator('#heading').textContent(), 'Stickies', 'clicking the eye stays on the view');
    // The last sticky note closes: the view goes away and the list goes back to All.
    await main.evaluate(() => { testState.openStickies = []; testState.fire('stickies-changed'); });
    await main.waitForFunction(() => ![...document.querySelectorAll('#primary-nav .nav-label')].some(el => el.textContent === 'Stickies'));
    assert.equal(await main.locator('#heading').textContent(), 'All Tasks');
    // Copy All Sticky Notes, from the menu: reading order, each under its title.
    await main.evaluate(() => testState.fire('menu', 'stickies-copy'));
    await main.waitForFunction(() => testState.calls.some(c => c.cmd === 'copy_rich'));
    assert.match(await main.evaluate(() => testState.calls.find(c => c.cmd === 'copy_rich').a.html), /^<h2>Write the email<\/h2>.*<h2>Plan the launch<\/h2>/);
    assert.match(await main.locator('#notice').textContent(), /2 sticky notes copied/);

    assert.deepEqual(errors, []);
    // ---- colors, like Windows Sticky Notes ----
    // The ⋯ on the strip opens a row of colors; picking one recolors the note (over its list's tint).
    fs.mkdirSync(path.join(__dirname, '..', 'artifacts', 'sticky-colors'), { recursive: true });
    const colored = await context.newPage();
    colored.on('pageerror', e => errors.push(e.message));
    await colored.setViewportSize({ width: 220, height: 220 });
    await colored.goto(`${url}?task=1`);
    await colored.locator('.task').first().waitFor();
    const tinted = await colored.evaluate(() => getComputedStyle(document.body).backgroundColor);
    await colored.locator('#sticky-color').click();
    assert.equal(await colored.locator('#sticky-menu .swatch').count(), 7);
    assert.equal(await colored.locator('#sticky-menu .swatch[aria-checked="true"]').getAttribute('aria-label'), 'Theme color');
    const colorsBox = await colored.locator('#sticky-menu').boundingBox();
    assert.ok(colorsBox.x >= 0 && colorsBox.x + colorsBox.width <= 220, 'the colors fit on a little sticky note');
    await colored.waitForTimeout(250);
    await colored.screenshot({ path: path.join(__dirname, '..', 'artifacts', 'sticky-colors', '01-sticky-menu.png') });
    await colored.locator('#sticky-menu .swatch[data-color="green"]').click();
    await colored.waitForFunction(() => document.body.dataset.color === 'green' && !document.body.dataset.tint);
    assert.deepEqual(await colored.evaluate(() => testState.calls.filter(c => c.cmd === 'set_color').pop().a), { id: 1, color: 'green' });
    assert.ok(await colored.locator('#sticky-menu').isHidden());
    assert.notEqual(await colored.evaluate(() => getComputedStyle(document.body).backgroundColor), tinted);
    await colored.screenshot({ path: path.join(__dirname, '..', 'artifacts', 'sticky-colors', '02-sticky-green.png') });
    await colored.locator('#sticky-color').click();
    await colored.locator('#sticky-menu .swatch[data-color=""]').click();
    await colored.waitForFunction(() => !document.body.dataset.color && !!document.body.dataset.tint);
    await colored.close();
    // In a stack each task keeps its own color, and the tint or color reaches the strip and buttons too.
    const multi = await context.newPage();
    multi.on('pageerror', e => errors.push(e.message));
    await multi.setViewportSize({ width: 220, height: 300 });
    await multi.goto(`${url}?task=1&stacked`);
    await multi.waitForFunction(() => document.querySelectorAll('.stack-tab').length === 2);
    await multi.evaluate(async () => { testState.tasks.find(t => t.id === 3).color = 'purple'; await renderStack(); });
    const look = await multi.evaluate(() => {
      const bg = el => getComputedStyle(el).backgroundColor;
      const probe = v => { const d = document.createElement('div'); d.style.background = v; document.body.append(d); const c = bg(d); d.remove(); return c; };
      const tabs = [...document.querySelectorAll('.stack-tab')];
      return { tabs: tabs.map(bg), body: bg(document.body), hover: getComputedStyle(document.body).getPropertyValue('--bg-hover'), noteBg: probe('var(--note-bg)'), theme: probe('var(--theme-note-bg)') };
    });
    assert.notEqual(look.tabs[0], look.tabs[1], 'two tasks, two colors in one stack');
    assert.equal(look.noteBg, look.body, "the front note's strip and buttons use its list tint");
    assert.notEqual(look.noteBg, look.theme);
    await multi.screenshot({ path: path.join(__dirname, '..', 'artifacts', 'sticky-colors', '04-multicolor-stack.png') });
    await multi.close();

    // The task menu stays short: colors are only on the sticky note.
    const mainColors = await context.newPage();
    await mainColors.goto(url);
    await mainColors.locator('.task[data-task-id="2"] > .line .title').click({ button: 'right' });
    assert.equal(await mainColors.locator('#task-menu .swatch').count(), 0);
    await mainColors.close();

    console.log('PASS: sticky strip (+, mark, copy, close), little square fitting (chips, folding, +N more, grow), list tint, rich copy, roll-up, default size, own drag, stacks (strips, preview, menu, copy, unstack, bring forward), Stickies view, hide/show and eye, Copy All, colors.');
  } finally {
    await browser.close();
  }
})().catch(e => { console.error(e); process.exit(1); });
