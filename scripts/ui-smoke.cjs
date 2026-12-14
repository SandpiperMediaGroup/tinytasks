// Run with Playwright installed: node scripts/ui-smoke.cjs
// PLAYWRIGHT_MODULE / PLAYWRIGHT_CHROMIUM_EXECUTABLE can point to an existing installation.
const assert = require('node:assert/strict');
const { pathToFileURL } = require('node:url');
const path = require('node:path');
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || 'playwright');

(async () => {
  const browser = await chromium.launch({ headless: true, executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE });
  try {
    // Rows glide and views fade (ui/motion.js). Measurements in these checks would land mid-glide,
    // so every window here runs with reduced motion unless it asks otherwise; motion-interactions
    // turns motion on to check it.
    const newContext = browser.newContext.bind(browser);
    browser.newContext = (options = {}) => newContext({ reducedMotion: 'reduce', ...options });
    const context = await browser.newContext({ viewport: { width: 360, height: 620 }, colorScheme: 'dark' });
    const installMock = () => {
      const now = Date.now() / 1000;
      const tasks = [
        { id: 1, title: 'Connect the payment flow', details: 'Add the secret, then test checkout.', agent: 'codex', chat: 'Billing launch', priority: 1, due: '2026-11-06', created_at: now, done_at: null, mydesk: false, link: '' },
        { id: 2, title: 'Review the pricing page', details: '', agent: '', chat: '', priority: 2, due: null, created_at: now - 86400, done_at: null, mydesk: true, link: '' },
      ];
      const listeners = {};
      const date = new Date(), today = `${date.getFullYear()}-${String(date.getMonth()+1).padStart(2,'0')}-${String(date.getDate()).padStart(2,'0')}`;
      const desk = { date: today, work_start: '09:00', work_end: '17:00', items: [], proposal: null, proposal_error: null };
      let proposalSequence = 1;
      const deskState = () => {
        const items = tasks.filter(t => t.mydesk && t.done_at == null).map(t => desk.items.find(item => item.id === t.id) || { id: t.id, start: null, duration: null });
        const proposal_error = desk.proposal?.items.some(item => !tasks.some(t => t.id === item.id && t.done_at == null)) ? 'Some suggested tasks are no longer available.' : null;
        return structuredClone({ ...desk, items, proposal_error });
      };
      window.testState = { tasks, chats: ['Billing launch', 'Later'], archives: [], calls: [], failSave: false, failUpdate: false, failLists: false,
        desk, failDesk: false,
        update: { current_version: '0.1.0', latest_version: '0.1.0', update_available: false },
        emit: () => listeners['tasks-changed']?.(), flushQuit: () => listeners['flush-before-quit']?.(), menu: id => listeners['menu']?.({ payload: id }), emitUpdate: () => listeners['updates-changed']?.({ payload: structuredClone(testState.update) }) };
      Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async text => { window.testClipboard = text; } } });
      window.__TAURI__ = {
        event: { listen: async (event, callback) => { listeners[event] = callback; } },
        core: { invoke: async (cmd, args = {}) => {
          window.testState.calls.push({ cmd, args });
          if (cmd === testState.holdNext) {
            testState.holdNext = null;
            await new Promise((resolve, reject) => {
              testState.release = (fail = false) => {
                delete testState.release;
                if (fail) reject(new Error('File unavailable'));
                else resolve();
              };
            });
          }
          const t = tasks.find(t => t.id === args.id);
          if (cmd === 'list' && testState.delayListOnce) {
            const delay = testState.delayListOnce, snapshot = structuredClone(tasks); testState.delayListOnce = 0;
            await new Promise(resolve => setTimeout(resolve, delay)); return snapshot;
          }
          if (cmd === 'get_task_questions') return {store_uuid:'fixture-store',questions:structuredClone(testState.questions || [])};
          if (cmd === 'open_detail_link') return null;
          if (cmd === 'get_empty_list_cleanup') return {eligible_count:testState.chats.filter(name=>!tasks.some(t=>t.chat===name && t.done_at == null)).length};
          if (cmd === 'archive_empty_lists') {
            if(testState.failLists) throw new Error('File unavailable');
            const names=testState.chats.filter(name=>!tasks.some(t=>t.chat===name && t.done_at == null));
            testState.chats=testState.chats.filter(name=>!names.includes(name));
            testState.archives.push(...tasks.filter(t=>names.includes(t.chat)));
            for(let i=tasks.length-1;i>=0;i--) if(names.includes(tasks[i].chat)) tasks.splice(i,1);
            return {archived_names:names,archived_count:names.length};
          }
          if (cmd === 'submit_question_response') {
            if(testState.failQuestion) throw new Error('File unavailable');
            const view=testState.questions.find(q=>q.question_id===args.questionId);
            if(view.revision.revision_id!==args.expectedRevisionId) throw new Error('stale_revision');
            view.revision.disposition=args.outcome;view.response={answer:args.answer};
            return {question:structuredClone(view)};
          }
          if (cmd === 'get_desk') return deskState();
          if (['review_desk', 'edit_desk_time', 'add_to_desk', 'set_work_hours'].includes(cmd)) {
            if (testState.failDesk) throw new Error('File unavailable');
            if (cmd === 'set_work_hours') { desk.work_start = args.start; desk.work_end = args.end; return deskState(); }
            if (args.date !== desk.date) throw new Error('This desk is from another day. Refresh My Desk.');
            if (args.proposalId && desk.proposal?.id !== args.proposalId) throw new Error('The suggestion changed. Refresh My Desk before reviewing it.');
            if (cmd === 'review_desk') {
              if (!desk.proposal || desk.proposal_error) throw new Error('The suggestion is no longer available.');
              if (args.accept) { desk.items = structuredClone(desk.proposal.items); tasks.forEach(t => { t.mydesk = desk.items.some(item => item.id === t.id); }); }
              desk.proposal = null;
            } else if (cmd === 'edit_desk_time') {
              const item = args.item;
              if (item.duration && (!item.start || Number(item.start.slice(0,2))*60+Number(item.start.slice(3))+item.duration > 1440)) throw new Error('Duration needs a start time and must end within the day.');
              if (args.proposalId) {
                desk.proposal.items = desk.proposal.items.map(entry => entry.id === item.id ? structuredClone(item) : entry); desk.proposal.id = `edited-${proposalSequence++}`;
              } else { desk.items = deskState().items.map(entry => entry.id === item.id ? structuredClone(item) : entry); }
            } else if (cmd === 'add_to_desk') {
              if (args.proposalId) { desk.proposal.items.push({ id:args.id, start:null, duration:null }); desk.proposal.id = `edited-${proposalSequence++}`; }
              else t.mydesk = true;
            }
            return deskState();
          }
          if (cmd === 'get_show_tray') return testState.showTray ?? true;
          if (cmd === 'set_show_tray') { testState.showTray = args.on; return null; }
          if (cmd === 'get_open_at_start') return testState.openAtStart ?? true;
          if (cmd === 'set_open_at_start') { testState.openAtStart = args.on; return null; }
          if (cmd === 'ai_access') {
            testState.assistants ??= { on: true, apps: [
              { id: 'claude', name: 'Claude', found: true, status: 'off', after: 'Quit and reopen Claude to finish.' },
              { id: 'codex', name: 'Codex', found: true, status: 'on', after: 'New Codex sessions will have it.' },
              { id: 'cursor', name: 'Cursor', found: false, status: 'off', after: '' } ] };
            return structuredClone(testState.assistants);
          }
          if (cmd === 'set_ai_access') { testState.assistants.on = args.on; return null; }
          if (cmd === 'set_assistant') { testState.assistants.apps.find(a => a.id === args.id).status = args.on ? 'on' : 'off'; return null; }
          if (cmd === 'app_info') return { version: '0.1.0', mcp: { mcpServers: { tinytasks: { command: 'C:\\Program Files\\TinyTasks\\tinytasks.exe', args: ['mcp'] } } } };
          if (cmd === 'other_apps') return [
            { id: 'tinynotes', name: 'TinyNotes', line: 'Notes for you and your agents', installed: !!testState.tinynotesInstalled },
            { id: 'timecal', name: 'TimeCal', line: 'Your calendar on a zoomable timeline', installed: false }];
          if (cmd === 'open_other_app') { testState.openedApp = args.id; return null; }
          if (cmd === 'install_update') {
            listeners['update-progress']?.({ payload: { stage: 'downloading', percent: 40 } });
            if (testState.installError) throw testState.installError;
            return new Promise(() => {});
          }
          if (cmd === 'check_for_updates') {
            if (testState.failUpdate) throw new Error('Could not reach GitHub. Please try again.');
            return structuredClone(testState.update);
          }
          if (cmd === 'location') return { short: 'This computer', folder: '/tmp/tinytasks-test' };
          if (cmd === 'archive_problem') return testState.archiveStuck || null;
          if (cmd === 'set_aside_archive') { testState.archiveStuck = null; return 'The unfinished archive was set aside.'; }
          if (cmd === 'list_chats') return [...new Set([...testState.chats, ...tasks.map(t => t.chat)])];
          if (['rename_list', 'archive_list', 'delete_list'].includes(cmd)) {
            if (testState.failLists) throw new Error('File unavailable');
            if (cmd === 'rename_list') {
              if (!args.newName.trim() || testState.chats.some(n => n !== args.name && n.toLowerCase() === args.newName.toLowerCase())) throw new Error('A list with that name already exists.');
              testState.chats = testState.chats.map(n => n === args.name ? args.newName : n);
              if (!testState.chats.includes(args.newName)) testState.chats.push(args.newName);
              tasks.filter(t => t.chat === args.name).forEach(t => { t.chat = args.newName; });
            } else {
              if (cmd === 'archive_list') testState.archives.push({ name: args.name, tasks: structuredClone(tasks.filter(t => t.chat === args.name)) });
              testState.chats = testState.chats.filter(n => n !== args.name);
              for (let i = tasks.length - 1; i >= 0; i--) if (tasks[i].chat === args.name) tasks.splice(i, 1);
              if (cmd === 'archive_list') return '/tmp/tinytasks-test/archive.md';
            }
          }
          if (cmd === 'create_list') {
            if (testState.chats.includes(args.name)) throw new Error('A list with that name already exists.');
            testState.chats.push(args.name);
            return [...testState.chats];
          }
          if (cmd === 'list_note') return structuredClone(tasks.filter(t => t.id === args.id || t.parent_id === args.id));
          if (cmd === 'edit_task') {
            if (window.testState.failSave) throw new Error('File unavailable');
            if (!t) throw new Error('That task is gone.');
            if ('expected' in args && args.expected !== ('title' in args ? t.title : t.details)) throw new Error('Changed somewhere else while you were editing.');
            for (const field of ['title', 'details', 'chat']) if (field in args) t[field] = args[field];
            if ('chat' in args) tasks.filter(c => c.parent_id === t.id).forEach(c => { c.chat = args.chat; });
          }
          if (cmd === 'quit_flushed') { testState.quitAnswers = [...(testState.quitAnswers || []), args.saved]; return null; }
          if (cmd === 'set_done') {
            t.done_at = args.done ? now : null;
            if (args.done) tasks.filter(c => c.parent_id === t.id).forEach(c => { c.done_at = now; });
            else if (t.parent_id) tasks.find(p => p.id === t.parent_id).done_at = null;
          }
          if (cmd === 'set_priority') t.priority = args.priority;
          if (cmd === 'set_due') t.due = args.due;
          if (cmd === 'set_desk') t.mydesk = args.on;
          if (cmd === 'delete_task') {
            for (let i = tasks.length - 1; i >= 0; i--) if (tasks[i].id === args.id || tasks[i].parent_id === args.id) tasks.splice(i, 1);
          }
          if (cmd === 'add_task') {
            if (window.testState.failSave) throw new Error('File unavailable');
            tasks.push({ ...tasks[0], id: Math.max(...tasks.map(t => t.id)) + 1, title: args.title, details: '', agent: '', chat: args.chat || '', priority: null, due: args.due || null, done_at: null, parent_id: null, mydesk: args.mydesk });
            if (args.mydesk && desk.proposal) { desk.proposal.items.push({id:tasks.at(-1).id,start:null,duration:null});desk.proposal.id=`edited-${proposalSequence++}`; }
          }
          if (cmd === 'add_subtask') {
            if (window.testState.failSave) throw new Error('File unavailable');
            const parent = tasks.find(t => t.id === args.parentId);
            const children = tasks.filter(t => t.parent_id === parent.id);
            tasks.push({ id: Math.max(...tasks.map(t => t.id)) + 1, title: args.title, details: '', agent: '', chat: parent.chat, link: parent.link,
              priority: null, due: null, created_at: now, done_at: null, mydesk: false, parent_id: parent.id, position: children.length, ordered: false });
            parent.done_at = null;
          }
          if (cmd === 'set_subtask_mode') t.ordered = args.ordered;
          if (cmd === 'reorder_subtasks') args.ids.forEach((id, position) => { tasks.find(t => t.id === id).position = position; });
          if (cmd === 'reorder_tasks') {
            if (window.testState.failSave) throw new Error('File unavailable');
            const current=tasks.filter(t=>t.parent_id==null).map(t=>t.id);
            if (JSON.stringify(current)!==JSON.stringify(args.expectedIds)) throw new Error('Tasks changed during dragging. Try again.');
            const ordered=args.ids.map(id=>tasks.find(t=>t.id===id));
            tasks.splice(0,tasks.length,...ordered,...tasks.filter(t=>t.parent_id!=null));
          }
          return structuredClone(tasks);
        } },
      };
    };
    await context.addInitScript(installMock);
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    const url = pathToFileURL(path.resolve(__dirname, '../ui/index.html')).href;
    if (process.env.HANDOFF_INTERACTIONS_ONLY) {
      await require('./handoff-interactions.cjs')(browser, installMock, url, errors);
      assert.deepEqual(errors, []); return;
    }
    if (process.env.USABILITY_INTERACTIONS_ONLY) {
      await require('./usability-interactions.cjs')(browser, installMock, url, errors);
      assert.deepEqual(errors, []); return;
    }
    if (process.env.SCROLL_INTERACTIONS_ONLY) {
      await require('./scroll-interactions.cjs')(browser, installMock, url, errors);
      assert.deepEqual(errors, []);
      return;
    }
    if (process.env.DESK_INTERACTIONS_ONLY) {
      await require('./desk-interactions.cjs')(browser, installMock, url, errors);
      assert.deepEqual(errors, []);
      return;
    }
    if (process.env.LIST_INTERACTIONS_ONLY) {
      await require('./list-interactions.cjs')(browser, installMock, url, errors);
      assert.deepEqual(errors, []);
      return;
    }
    if (process.env.MOTION_INTERACTIONS_ONLY) {
      await require('./motion-interactions.cjs')(browser, installMock, url, errors);
      assert.deepEqual(errors, []);
      return;
    }
    if (process.env.TITLE_INTERACTIONS_ONLY) {
      await require('./title-interactions.cjs')(browser, installMock, url, errors);
      assert.deepEqual(errors, []);
      return;
    }
    if (process.env.SIDEBAR_INTERACTIONS_ONLY) {
      await require('./sidebar-interactions.cjs')(browser, installMock, url, errors);
      assert.deepEqual(errors, []);
      return;
    }
    await page.goto(url);
    // An archive that couldn't finish shows above the list, which still shows, and can be set aside.
    await page.waitForSelector('.task');
    await page.evaluate(() => { testState.archiveStuck = 'An interrupted archive move needs attention.'; });
    await page.locator('#archive-stuck .retry').evaluate(b => b.click());
    await page.waitForSelector('#archive-stuck:not([hidden])');
    assert.ok(await page.locator('.task').count() > 0);
    await page.locator('#archive-stuck .set-aside').click();
    await page.waitForSelector('#archive-stuck', { state: 'hidden' });
    assert.ok(await page.evaluate(() => testState.calls.some(c => c.cmd === 'set_aside_archive')));
    const taskAction = async (app, task, action) => {
      await task.locator(':scope > .line').hover();
      await task.locator(':scope > .line .more').click();
      await app.locator(`#task-menu [data-action="${action}"]`).click();
    };
    const first = page.locator('.task').first();
    await first.waitFor();
    assert.equal(await page.locator('#pin, .edit').count(), 0);
    assert.equal(await page.locator('.stamp').count(), 0);
    assert.match(await first.locator('.time').getAttribute('title'), /^Added /);
    assert.equal(await first.locator('.time-sub').getAttribute('title'), await first.locator('.time').getAttribute('title'));
    await page.locator('#display').dispatchEvent('click');
    await page.locator('[data-property="priority"]').click();
    assert.equal(await first.locator('.line > .row-status > .prio').isVisible(), false);
    await page.locator('[data-property="id"]').click();
    assert.equal(await first.locator('.task-id').innerText(), '#1');
    await page.reload();
    await first.waitFor();
    assert.equal(await first.locator('.line > .row-status > .prio').isVisible(), false);
    assert.equal(await first.locator('.task-id').isVisible(), true);

    await page.locator('.group-head').first().click();
    assert.equal(await first.isVisible(), false);
    await page.reload();
    assert.equal(await page.locator('.group-head').first().getAttribute('aria-expanded'), 'false');
    await page.locator('.group-head').first().focus();
    await page.keyboard.press('Enter');
    assert.equal(await first.isVisible(), true);

    // Text edits without opening details; row whitespace opens them normally.
    await first.locator('.title-text').click();
    assert.equal(await first.evaluate(el=>el.classList.contains('editing')),true);
    await first.locator('textarea').fill('Updated task title');
    await page.evaluate(() => { testState.tasks[0].details = 'Changed by an agent'; testState.emit(); });
    assert.equal(await first.locator('textarea').inputValue(), 'Updated task title');
    await first.locator('textarea').press('Enter');
    await page.waitForFunction(() => document.querySelector('.title-text')?.textContent === 'Updated task title');
    assert.equal(await first.locator('.title-text').evaluate(el => el === document.activeElement), true);
    assert.equal(await page.evaluate(() => testState.tasks[0].details), 'Changed by an agent');
    assert.deepEqual(await page.evaluate(() => testState.calls.find(c => c.cmd === 'edit_task').args), { id: 1, title: 'Updated task title', expected: 'Connect the payment flow', expectedUid: null });
    await first.locator('.line').focus();
    await page.keyboard.press('Enter');
    assert.equal(await first.locator('.body').isVisible(), true);
    await first.locator('.title-text').click();
    await first.locator('textarea').fill('Switch directly between fields');
    await first.locator('.body').click({ delay: 100 });
    await first.locator('.edit-details').waitFor();
    assert.equal(await first.locator('.title-text').innerText(), 'Switch directly between fields');
    await first.locator('textarea').fill('Discard me');
    await first.locator('textarea').press('Escape');
    assert.equal(await first.locator('.body').innerText(), 'Changed by an agent');
    await first.locator('.title-text').click();
    await first.locator('.body').click();
    await first.locator('.edit-details').fill('No-op blur must not close this editor');
    await first.locator('.edit-details').press('Escape');
    // Enter continues a list in details, and Enter on an empty item ends it.
    await first.locator('.body').click();
    await first.locator('.edit-details').fill('Steps:');
    await first.locator('.edit-details').press('End');
    await page.keyboard.press('Enter'); await page.keyboard.type('- [ ] call'); await page.keyboard.press('Enter'); await page.keyboard.type('buy');
    await page.keyboard.press('Enter'); await page.keyboard.press('Enter'); await page.keyboard.type('1. a'); await page.keyboard.press('Enter'); await page.keyboard.type('b');
    assert.equal(await first.locator('.edit-details').inputValue(), 'Steps:\n- [ ] call\n- [ ] buy\n1. a\n2. b');
    await first.locator('.edit-details').press('Escape');

    // Clicking outside text saves and keeps the newly opened details open.
    await first.locator('.title-text').click();
    await first.locator('textarea').fill('Saved on blur');
    await page.locator('header').click({ position: { x: 170, y: 5 } });
    await page.waitForFunction(() => document.querySelector('.title-text')?.textContent === 'Saved on blur');
    assert.equal(await first.locator('.title-text:focus').count(), 1, 'clicking blank space leaves focus on the saved title');

    // Failed writes preserve the draft so retrying is possible.
    await page.evaluate(() => { testState.failSave = true; });
    await first.locator('.title-text').click();
    await first.locator('textarea').fill('Retry this edit');
    await first.locator('textarea').press('Enter');
    await page.waitForFunction(() => !document.querySelector('.edit-title').readOnly);
    assert.equal(await first.locator('textarea').inputValue(), 'Retry this edit');
    assert.match(await page.locator('#notice').innerText(), /Couldn't save/);
    await page.evaluate(() => { testState.failSave = false; });
    await first.locator('textarea').press('Enter');
    await page.waitForFunction(() => document.querySelector('.title-text')?.textContent === 'Retry this edit');

    // The same text changed elsewhere while editing: nothing is replaced until the user decides.
    await first.locator('.title-text').click();
    await first.locator('textarea').fill('My wording');
    await page.evaluate(() => { testState.tasks[0].title = 'An agent reworded this'; });
    await first.locator('textarea').press('Enter');
    await page.waitForSelector('.edit-conflict:not([hidden])');
    assert.match(await page.locator('.edit-conflict').innerText(), /changed somewhere else too/);
    // Pressing Enter again, or clicking away, still doesn't replace it.
    await first.locator('textarea').press('Enter');
    await page.waitForTimeout(100);
    assert.equal(await page.evaluate(() => testState.tasks[0].title), 'An agent reworded this');
    assert.equal(await first.locator('textarea').inputValue(), 'My wording');
    await first.locator('textarea').press('Escape');
    await page.waitForFunction(() => document.querySelector('.title-text')?.textContent === 'An agent reworded this');
    await first.locator('.title-text').click();
    await first.locator('textarea').fill('My wording');
    await page.evaluate(() => { testState.tasks[0].title = 'Reworded again'; });
    await first.locator('textarea').press('Enter');
    await page.waitForSelector('.edit-conflict:not([hidden])');
    // Keep mine replaces the other version on purpose.
    await page.locator('.edit-conflict [data-act="mine"]').click();
    await page.waitForFunction(() => document.querySelector('.title-text')?.textContent === 'My wording');

    // Quitting: an edit that can't be saved stops the quit; once it saves, the window says so.
    await first.locator('.title-text').click();
    await first.locator('textarea').fill('Typed before quitting');
    await page.evaluate(() => { testState.failSave = true; testState.flushQuit(); });
    await page.waitForFunction(() => testState.quitAnswers?.length === 1);
    assert.deepEqual(await page.evaluate(() => testState.quitAnswers), [false]);
    assert.equal(await first.locator('textarea').inputValue(), 'Typed before quitting');
    await page.evaluate(() => { testState.failSave = false; testState.flushQuit(); });
    await page.waitForFunction(() => testState.quitAnswers?.length === 2);
    assert.deepEqual(await page.evaluate(() => testState.quitAnswers), [false, true]);
    await page.waitForFunction(() => document.querySelector('.title-text')?.textContent === 'Typed before quitting');
    await page.evaluate(() => { testState.tasks[0].title = 'Retry this edit'; testState.emit(); });
    await page.waitForFunction(() => document.querySelector('.title-text')?.textContent === 'Retry this edit');
    await taskAction(page, first, 'open-note');
    assert.equal(await page.evaluate(() => testState.calls.filter(c => c.cmd === 'open_note' && c.args.id === 1).length), 1);

    await page.locator('#display').dispatchEvent('click');
    await page.screenshot({ path: '/tmp/tinytasks-display.png' });
    await page.setViewportSize({ width: 280, height: 520 });
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);

    const note = await context.newPage();
    note.on('pageerror', e => errors.push(e.message));
    await note.goto(`${url}?task=1`);
    await note.locator('.task').waitFor();
    assert.equal(await note.locator('.task').count(), 1);
    assert.equal(await note.locator('header').isVisible(), false);
    assert.equal(await note.locator('.body').isVisible(), true);
    assert.equal(await note.locator('.task .open-note').count(), 0);
    assert.equal(await note.locator('.meta').count(), 0);
    assert.equal(await note.locator('.note-root > .line .sub').count(), 0, 'the row details move to the bottom of the note');
    assert.equal(await note.locator('.subtasks-head').isVisible(), false);
    await note.locator('#note-handle').click({ position: { x: 90, y: 10 } });
    assert.ok(await note.evaluate(() => testState.calls.some(c => c.cmd === 'drag_start')));
    await note.evaluate(() => { testState.tasks[0].title = 'Synced from the list'; testState.emit(); });
    await note.waitForFunction(() => document.querySelector('.title-text')?.textContent === 'Synced from the list');
    await note.locator('#note-complete .check').click();
    await note.waitForSelector('.task.done');
    assert.match(await note.locator('.time').getAttribute('title'), /^Done .+\nAdded /);
    await note.locator('#note-complete .check').click();
    await note.waitForSelector('.task:not(.done)');
    await note.screenshot({ path: '/tmp/tinytasks-note.png' });
    const noteTitle = await note.locator('.title').evaluate(el => ({ x: el.getBoundingClientRect().x, font: getComputedStyle(el).fontSize }));
    await note.locator('.title-text').click();
    assert.equal(await note.locator('.edit-title').evaluate(el => getComputedStyle(el).fontSize), noteTitle.font);
    await note.locator('.edit-title').press('Escape');
    const noteBody = await note.locator('.body').evaluate(el => ({ x: el.getBoundingClientRect().x, width: el.getBoundingClientRect().width, font: getComputedStyle(el).fontSize, line: getComputedStyle(el).lineHeight }));
    assert.equal(noteBody.x, noteTitle.x);
    assert.equal(await note.locator('.note-root > .line > .check').count(), 0);
    assert.equal(await note.locator('#note-complete .check').isVisible(), true);
    await note.locator('.body').click();
    const editBody = await note.locator('.edit-details').evaluate(el => ({ x: el.getBoundingClientRect().x, width: el.getBoundingClientRect().width, font: getComputedStyle(el).fontSize, line: getComputedStyle(el).lineHeight }));
    assert.deepEqual(editBody, noteBody);
    await note.locator('.edit-details').press('Escape');
    await note.locator('.title-text').click();
    await note.locator('.edit-title').fill('Saved before closing the note');
    await note.locator('#close-note').click();
    assert.equal(await note.evaluate(() => testState.tasks[0].title), 'Saved before closing the note');
    assert.ok(await note.evaluate(() => testState.calls.some(c => c.cmd === 'close_note')));
    await note.evaluate(() => { testState.tasks.splice(0, 1); testState.emit(); });
    await note.waitForSelector('#empty:not([hidden])');
    assert.equal(await note.locator('#empty').innerText(), 'This task was deleted.');

    // Subtasks use the real row renderer: independent editing, details, completion, and ordering.
    const sub = await context.newPage();
    sub.on('pageerror', e => errors.push(e.message));
    await sub.goto(url);
    await sub.evaluate(() => localStorage.clear());
    await sub.reload();
    const task = (id) => sub.locator(`.task[data-task-id="${id}"]`);
    const opacity = (locator) => locator.evaluate(el => getComputedStyle(el).opacity);
    const group = sub.locator('.group-head').first();
    await sub.mouse.move(0, 0);
    assert.equal(await opacity(group.locator('.group-chevron')), '0');
    await group.hover();
    assert.equal(await opacity(group.locator('.group-chevron')), '1');
    await sub.mouse.move(0, 0);
    await group.focus();
    assert.equal(await opacity(group.locator('.group-chevron')), '1');
    await task(1).locator(':scope > .line').focus();
    await sub.keyboard.press('Enter');
    const head = task(1).locator('.subtasks-head').first();
    const firstSubtask = sub.locator('#task-menu .first-subtask');
    assert.equal(await head.isVisible(), false);
    await taskAction(sub, task(1), 'first-subtask');
    assert.equal(await head.isVisible(), true);
    await sub.getByRole('textbox', { name: 'New subtask', exact: true }).press('Escape');
    assert.equal(await head.isVisible(), false);
    await taskAction(sub, task(1), 'first-subtask');
    for (const title of ['Create the Stripe API key', 'Add the secret in Vercel', 'Deploy and test checkout']) {
      await sub.getByRole('textbox', { name: 'New subtask', exact: true }).fill(title);
      await sub.getByRole('textbox', { name: 'New subtask', exact: true }).press('Enter');
    }
    await sub.getByRole('textbox', { name: 'New subtask', exact: true }).press('Escape');
    assert.equal(await sub.locator('.subtask').count(), 3);
    await task(3).locator(':scope > .line').click({ button: 'right' });
    assert.equal(await firstSubtask.isVisible(), false);
    await sub.keyboard.press('Escape');
    assert.equal(await sub.locator('#count').innerText(), '2');
    await sub.mouse.move(0, 0);
    assert.equal(await opacity(head.locator('.mode-chip')), '1');
    await head.locator('.add-subtask').focus();
    assert.equal(await opacity(head.locator('.mode-chip')), '1');
    await head.locator('.add-subtask').press('Enter');
    await sub.getByRole('textbox', { name: 'New subtask', exact: true }).press('Escape');
    await head.hover();
    await head.locator('.mode-chip').click();
    assert.equal(await sub.locator('.subtask-number').count(), 3);
    const geometry = await task(3).evaluate(el => ({
      check: el.querySelector('.check').getBoundingClientRect().left,
      numberRight: el.querySelector('.subtask-number').getBoundingClientRect().right,
      header: el.closest('.subtasks').querySelector('.subtasks-head > span').getBoundingClientRect().left,
      height: el.querySelector('.line').getBoundingClientRect().height,
      textBottom: el.querySelector('.title').getBoundingClientRect().bottom,
      controlsTop: el.querySelector('.row-status').getBoundingClientRect().top,
    }));
    assert.equal(geometry.check, geometry.header);
    assert.equal(geometry.check - geometry.numberRight, 14);
    assert.ok(geometry.height < 36);
    assert.ok(geometry.controlsTop < geometry.textBottom, 'Compact subtask controls share the title line');
    // Opening the parent must not accidentally expand every nested details panel.
    assert.equal(await task(3).locator('.body').isVisible(), false);
    await task(4).locator(':scope > .line').focus();
    await sub.keyboard.press('Enter');
    assert.equal(await task(4).locator('.body').isVisible(), true);
    assert.equal(await task(3).locator('.body').isVisible(), false);
    const bodyBefore = await task(4).locator('.body').evaluate(el => ({x:el.getBoundingClientRect().x, width:el.getBoundingClientRect().width, font:getComputedStyle(el).fontSize}));
    await task(4).locator('.body').click();
    const bodyDuring = await task(4).locator('.edit-details').evaluate(el => ({x:el.getBoundingClientRect().x, width:el.getBoundingClientRect().width, font:getComputedStyle(el).fontSize}));
    assert.deepEqual(bodyDuring, bodyBefore);
    await task(4).locator('textarea').fill('Open the environment settings. Add STRIPE_KEY, then redeploy.');
    await task(4).locator('textarea').press('Control+Enter');
    await sub.waitForFunction(() => testState.tasks.find(t => t.id === 4).details.startsWith('Open the environment'));
    assert.equal(await task(4).locator('.body').evaluate(el => el === document.activeElement), true);
    // Blank details gutters collapse only their own task, not the parent or active controls.
    await task(4).locator(':scope > .details > .details-inner > .details-pad').click({ position: { x: 5, y: 5 } });
    assert.equal(await task(4).locator(':scope > .line').getAttribute('aria-expanded'), 'false');
    assert.equal(await task(1).locator(':scope > .line').getAttribute('aria-expanded'), 'true');
    await task(4).locator(':scope > .line').focus();
    await sub.keyboard.press('Enter');
    await task(1).locator(':scope > .details > .details-inner > .details-pad').click({ position: { x: 5, y: 5 } });
    assert.equal(await task(1).locator(':scope > .line').getAttribute('aria-expanded'), 'false');
    await task(1).locator(':scope > .line').focus();
    await sub.keyboard.press('Enter');
    const parentPad = task(1).locator(':scope > .details > .details-inner > .details-pad');
    await sub.waitForTimeout(200); // Wait for the one-branch collapse/open transition.
    const padBounds = await parentPad.boundingBox();
    await parentPad.click({ position: { x: 80, y: padBounds.height - 3 } });
    assert.equal(await task(1).locator(':scope > .line').getAttribute('aria-expanded'), 'false');
    await task(1).locator(':scope > .line').focus();
    await sub.keyboard.press('Enter');
    await task(3).locator(':scope > .line').dragTo(task(5).locator(':scope > .line'));
    const order = () => sub.locator('.subtask').evaluateAll(els => els.map(el => Number(el.dataset.taskId)));
    assert.deepEqual(await order(), [4, 5, 3]);
    await task(4).locator(':scope > .line').focus();
    await sub.keyboard.press('Alt+ArrowDown');
    assert.deepEqual(await order(), [5, 4, 3]);
    await head.hover();
    await head.locator('.mode-chip').click();
    assert.equal(await sub.locator('.subtask-number').count(), 0);
    assert.deepEqual(await order(), [5, 4, 3]);
    await head.locator('.mode-chip').click();
    await task(3).locator(':scope > .line > .check').click();
    assert.match(await task(1).locator(':scope > .line > .check').getAttribute('aria-label'), /1 of 3/);
    assert.match(await task(1).locator(':scope > .line .subtask-count').getAttribute('title'), /1 of 3/);
    assert.equal(await task(1).locator('button[title]:not(.subtask-count)').count(), 0);
    assert.equal(await task(3).isVisible(), true);
    assert.equal(await sub.locator('#count').innerText(), '2');
    await sub.setViewportSize({ width: 360, height: 760 });
    await sub.mouse.move(0, 0);
    await sub.screenshot({ path: '/tmp/tinytasks-subtasks.png' });
    await head.hover();
    await sub.screenshot({ path: '/tmp/tinytasks-subtasks-hover.png' });
    await sub.setViewportSize({ width: 280, height: 620 });
    assert.equal(await sub.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    assert.equal(await sub.locator('.task .actions, .task .meta').count(), 0);
    await task(4).locator(':scope > .line').hover();
    const paddedHover = await task(4).locator(':scope > .line').evaluate(el => ({
      left:getComputedStyle(el,'::before').left, right:getComputedStyle(el,'::before').right,
      buttonRight:el.querySelector('.more').getBoundingClientRect().right, rightEdge:el.getBoundingClientRect().right,
    }));
    assert.equal(paddedHover.left, '-8px');
    assert.equal(paddedHover.right, '-8px');
    assert.ok(paddedHover.buttonRight <= paddedHover.rightEdge);
    await taskAction(sub, task(4), 'open-note');
    assert.equal(await sub.evaluate(() => testState.calls.filter(c => c.cmd === 'open_note' && c.args.id === 4).length), 1);
    // New-subtask drafts survive external refresh and failed saves.
    await head.hover();
    await head.locator('.add-subtask').click();
    await sub.getByRole('textbox', { name: 'New subtask', exact: true }).fill('Keep this draft');
    await sub.evaluate(() => { testState.failSave = true; testState.emit(); });
    await sub.getByRole('textbox', { name: 'New subtask', exact: true }).press('Enter');
    assert.equal(await sub.getByRole('textbox', { name: 'New subtask', exact: true }).inputValue(), 'Keep this draft');
    await sub.getByRole('textbox', { name: 'New subtask', exact: true }).press('Escape');
    assert.equal(await sub.locator('.subtask').count(), 3);
    await sub.evaluate(() => { testState.failSave = false; });
    // A parent note includes its children, and child notes remain independent.
    await sub.evaluate(() => { window.noteFixture = structuredClone(testState.tasks); });
    const fixture = await sub.evaluate(() => noteFixture);
    await note.goto(`${url}?task=1`);
    await note.evaluate(fixture => { testState.tasks.splice(0, testState.tasks.length, ...fixture); testState.emit(); }, fixture);
    await note.waitForSelector('.subtask');
    assert.equal(await note.locator('.subtask').count(), 3);
    await note.setViewportSize({ width: 340, height: 360 });
    await note.mouse.move(0, 0);
    await note.screenshot({ path: '/tmp/tinytasks-paper-note.png' });

    // My desk selects individual subtasks, with parent context instead of an implicit parent card.
    const desk = await context.newPage();
    desk.on('pageerror', e => errors.push(e.message));
    await desk.goto(url);
    await desk.evaluate(fixture => {
      testState.tasks.splice(0, testState.tasks.length, ...fixture);
      testState.tasks.find(t => t.id === 4).mydesk = true;
      testState.emit();
    }, fixture);
    await desk.evaluate(() => testState.menu('view:desk'));
    const deskChild = desk.locator('#open > section > ul > .task[data-task-id="4"]');
    assert.equal(await desk.locator('.task[data-task-id="1"], .task[data-task-id="3"], .task[data-task-id="5"]').count(), 0);
    assert.equal(await desk.locator('#count').innerText(), '2');
    await deskChild.locator(':scope > .line').focus();
    await desk.keyboard.press('Enter');
    assert.equal(await deskChild.locator('.parent-context').innerText(), 'Connect the payment flow');
    assert.equal(await deskChild.locator('.parent-context svg').count(), 1);
    assert.equal(await deskChild.locator('.subtask-number').count(), 0);
    assert.equal(await deskChild.locator('.body').innerText(), 'Open the environment settings. Add STRIPE_KEY, then redeploy.');
    await deskChild.locator(':scope > .line').click({ button: 'right' });
    assert.equal(await desk.locator('#task-menu .first-subtask').isVisible(), false);
    await desk.keyboard.press('Escape');
    await deskChild.locator('.title-text').click();
    await deskChild.locator('textarea').fill('Add the production secret');
    await deskChild.locator('textarea').press('Enter');
    assert.equal(await desk.evaluate(() => testState.tasks.find(t => t.id === 1).title), 'Connect the payment flow');
    await desk.setViewportSize({ width: 360, height: 520 });
    await desk.screenshot({ path: '/tmp/tinytasks-desk-subtask.png' });
    await desk.setViewportSize({ width: 280, height: 520 });
    assert.equal(await desk.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    await taskAction(desk, deskChild, 'set-desk');
    assert.equal(await deskChild.count(), 0);
    assert.equal(await desk.locator('#count').innerText(), '1');
    await desk.evaluate(() => {
      testState.tasks.find(t => t.id === 4).mydesk = true;
      testState.tasks.find(t => t.id === 1).mydesk = true;
      testState.emit();
    });
    await desk.locator('.task[data-task-id="1"] > .line').focus();
    await desk.keyboard.press('Enter');
    assert.equal(await desk.locator('.task[data-task-id="4"]').count(), 1);
    assert.equal(await desk.locator('#count').innerText(), '3');
    await deskChild.locator(':scope > .line > .check').click();
    await deskChild.waitFor({ state: 'detached' });
    assert.equal(await desk.evaluate(() => testState.tasks.find(t => t.id === 1).done_at), null);
    assert.equal(await desk.evaluate(() => testState.tasks.find(t => t.id === 5).done_at), null);

    await taskAction(sub, task(4), 'delete');
    assert.equal(await sub.locator('.subtask').count(), 2);
    await sub.evaluate(() => { testState.tasks.splice(2); testState.emit(); });
    await head.waitFor({ state: 'hidden' });
    assert.equal(await head.isVisible(), false);
    await task(1).locator(':scope > .line').click({ button: 'right' });
    assert.equal(await firstSubtask.isVisible(), true);
    await sub.keyboard.press('Escape');
    // Grouping and ordering are independent, persisted per view, and never reorder stored subtasks.
    const layout = await context.newPage();
    layout.on('pageerror', e => errors.push(e.message));
    await layout.goto(url);
    await layout.evaluate(() => localStorage.clear());
    await layout.reload();
    await layout.evaluate(() => {
      const base = testState.tasks[0], now = Date.now() / 1000;
      const day = n => new Date(Date.now() + n * 86400000).toISOString().slice(0, 10);
      const make = (id, title, extra) => ({ ...base, id, title, details: '', parent_id: null, created_at: now - id * 100, done_at: null, mydesk: true, ...extra });
      testState.tasks.splice(0, testState.tasks.length,
        make(11, 'Gamma', { chat: 'Alpha', priority: 1, due: day(-1) }),
        make(12, 'Alpha', { chat: 'Alpha', priority: 2, due: day(5) }),
        make(13, 'Zeta', { chat: 'Beta', priority: 0, due: day(1) }),
        make(14, 'Delta', { chat: 'Alpha', priority: null, due: null }),
        make(15, 'Finished earlier', { done_at: now - 100 }),
        make(16, 'Finished later', { done_at: now - 10 }),
        make(17, 'A step', { parent_id: 11, position: 1, mydesk: false }),
        make(18, 'Z step', { parent_id: 11, position: 0, mydesk: false }));
      testState.emit();
      window.originalLayoutTasks = JSON.stringify(testState.tasks);
    });
    const chooseLayout = async (id, value) => {
      await layout.locator(id).click();
      await layout.locator(`#layout-options [data-value="${value}"]`).click();
    };
    const roots = () => layout.locator('#open > section > ul > .task').evaluateAll(els => els.map(el => Number(el.dataset.taskId)));
    await layout.locator('#group').dispatchEvent('click');
    assert.equal(await layout.locator('#group-menu .layout-setting').count(), 2);
    assert.equal(await layout.locator('#group-menu select').count(), 0);
    await layout.locator('#group-field').focus();
    await layout.keyboard.press('ArrowDown');
    assert.equal(await layout.locator('#layout-options [aria-checked="true"]').getAttribute('data-value'), await layout.locator('#group-field').getAttribute('data-value'));
    await layout.keyboard.press('Escape');
    assert.equal(await layout.locator('#layout-options').isVisible(), false);
    assert.equal(await layout.locator('#group-menu').isVisible(), true);
    assert.equal(await layout.locator('#group-field').evaluate(el => el === document.activeElement), true);
    await layout.keyboard.press('ArrowDown');
    await layout.keyboard.press('Home');
    await layout.keyboard.press('Enter');
    assert.equal(await layout.locator('#group-field').getAttribute('data-value'), 'none');
    assert.equal(await layout.locator('.group-head').count(), 0);
    assert.equal(await layout.locator('#group-direction').isDisabled(), true);
    await layout.locator('#order-field').click();
    assert.equal(await layout.locator('#layout-options [data-value="completed"]').count(), 0);
    await layout.keyboard.press('Escape');
    await chooseLayout('#order-field', 'priority');
    assert.deepEqual(await roots(), [13, 11, 12, 14]);
    await layout.locator('#order-direction').click();
    assert.deepEqual(await roots(), [12, 11, 13, 14]);
    await chooseLayout('#order-field', 'due');
    assert.deepEqual(await roots(), [11, 13, 12, 14]);
    await layout.locator('#order-direction').click();
    assert.deepEqual(await roots(), [12, 13, 11, 14]);
    await chooseLayout('#order-field', 'name');
    assert.deepEqual(await roots(), [12, 14, 11, 13]);
    await layout.locator('#order-direction').click();
    assert.deepEqual(await roots(), [13, 11, 14, 12]);
    await chooseLayout('#order-field', 'added');
    assert.deepEqual(await roots(), [11, 12, 13, 14]);
    await layout.locator('#order-direction').click();
    assert.deepEqual(await roots(), [14, 13, 12, 11]);
    await chooseLayout('#group-field', 'priority');
    assert.deepEqual(await roots(), [13, 11, 12, 14]);
    await layout.locator('#group-direction').click();
    assert.deepEqual(await roots(), [12, 11, 13, 14]);
    await chooseLayout('#group-field', 'chat');
    await chooseLayout('#order-field', 'due');
    assert.deepEqual(await roots(), [11, 12, 14, 13]);
    await layout.locator('#group-direction').click();
    assert.deepEqual(await roots(), [13, 11, 12, 14]);
    await layout.keyboard.press('Escape');
    await layout.locator('.task[data-task-id="11"] > .line').focus();
    await layout.keyboard.press('Enter');
    const steps = () => layout.locator('.task[data-task-id="11"] .subtask').evaluateAll(els => els.map(el => Number(el.dataset.taskId)));
    assert.deepEqual(await steps(), [18, 17]);
    await layout.locator('#group').dispatchEvent('click');
    await chooseLayout('#order-field', 'name');
    assert.deepEqual(await steps(), [18, 17]);
    await layout.locator('#order-direction').click();
    assert.deepEqual(await steps(), [18, 17]);
    await layout.setViewportSize({ width: 280, height: 520 });
    const bounds = await layout.locator('#group-menu').boundingBox();
    assert.ok(bounds.x >= 0 && bounds.x + bounds.width <= 280);
    await layout.locator('#group-field').click();
    const optionBounds = await layout.locator('#layout-options').boundingBox();
    assert.ok(optionBounds.x >= 0 && optionBounds.x + optionBounds.width <= 280);
    await layout.keyboard.press('Escape');
    await layout.setViewportSize({ width: 360, height: 560 });
    await layout.screenshot({ path: '/tmp/tinytasks-grouping-ordering.png' });
    await layout.emulateMedia({ colorScheme: 'light' });
    await layout.locator('#group-menu').screenshot({ path: '/tmp/tinytasks-group-menu-light.png' });
    await layout.locator('#order-field').click();
    await layout.screenshot({ path: '/tmp/tinytasks-custom-order-light.png' });
    await layout.emulateMedia({ colorScheme: 'dark' });
    await layout.screenshot({ path: '/tmp/tinytasks-custom-order-dark.png' });
    await layout.locator('header').click({ position: { x: 2, y: 2 } });
    assert.equal(await layout.locator('#layout-options').isVisible(), false);
    assert.equal(await layout.locator('#group-menu').isVisible(), false);
    await layout.evaluate(() => testState.menu('view:desk'));
    assert.equal(await layout.locator('#group').isVisible(), false);
    assert.equal(await layout.locator('.group-head').count(), 0);
    await layout.evaluate(() => testState.menu('view:done'));
    assert.equal(await layout.locator('#group-field').getAttribute('data-value'), 'none');
    assert.equal(await layout.locator('#order-field').getAttribute('data-value'), 'completed');
    assert.deepEqual(await roots(), [16, 15]);
    await layout.locator('#group').dispatchEvent('click');
    await layout.locator('#order-field').click();
    assert.equal(await layout.locator('#layout-options [data-value="completed"]').getAttribute('aria-checked'), 'true');
    await layout.keyboard.press('Escape');
    await layout.locator('#order-direction').click();
    assert.deepEqual(await roots(), [15, 16]);
    await chooseLayout('#group-field', 'chat');
    assert.equal(await layout.locator('.group-head').count(), 1);
    await layout.evaluate(() => testState.menu('view:all'));
    assert.equal(await layout.locator('#group-field').getAttribute('data-value'), 'chat');
    assert.equal(await layout.locator('#order-field').getAttribute('data-value'), 'name');
    assert.equal(await layout.locator('#group-direction').getAttribute('data-descending'), 'true');
    assert.equal(await layout.locator('#order-direction').getAttribute('data-descending'), 'true');
    assert.equal(await layout.evaluate(() => JSON.stringify(testState.tasks) === originalLayoutTasks), true);
    await layout.reload();
    assert.equal(await layout.locator('#group-field').getAttribute('data-value'), 'chat');
    assert.equal(await layout.locator('#order-field').getAttribute('data-value'), 'name');
    assert.equal(await layout.locator('#order-direction').getAttribute('data-descending'), 'true');
    await layout.evaluate(() => {
      localStorage.setItem('listLayouts', '{invalid');
      localStorage.setItem('groupBy', 'priority');
      localStorage.setItem('lowFirst', '1');
    });
    await layout.reload();
    assert.equal(await layout.locator('#group-field').getAttribute('data-value'), 'priority');
    assert.equal(await layout.locator('#group-direction').getAttribute('data-descending'), 'true');
    // One icon menu serves overflow, context click, and keyboard access.
    const actions = await context.newPage();
    actions.on('pageerror', e => errors.push(e.message));
    await actions.goto(url);
    await actions.evaluate(() => localStorage.clear());
    await actions.reload();
    await actions.setViewportSize({width:280,height:520});
    if (await actions.locator('body').evaluate(el => el.classList.contains('mac-titlebar'))) {
      const controls = await actions.locator('header').evaluate(el => ({
        height:el.getBoundingClientRect().height,
        left:document.getElementById('view-title').getBoundingClientRect().left,
        viewRight:document.getElementById('heading').getBoundingClientRect().right,
        toolsLeft:el.querySelector('.tools').getBoundingClientRect().left,
        right:el.querySelector('.tools').getBoundingClientRect().right,
      }));
      assert.equal(controls.height,44);
      assert.ok(controls.left >= 72 && controls.viewRight <= controls.toolsLeft && controls.right <= 280);
    }
    await actions.setViewportSize({width:360,height:620});
    // Windows uses the shared header layout, without the Mac traffic-light inset.
    const windowsContext = await browser.newContext({ viewport: { width: 360, height: 620 } });
    await windowsContext.addInitScript(installMock);
    await windowsContext.addInitScript(() => Object.defineProperty(navigator, 'platform', { value: 'Win32' }));
    const windowsPage = await windowsContext.newPage();
    windowsPage.on('pageerror', e => errors.push(e.message));
    await windowsPage.goto(url);
    await windowsPage.locator('.task').first().waitFor();
    assert.equal(await windowsPage.locator('body').evaluate(el => el.classList.contains('mac-titlebar')), false);
    const headerGeometry = () => windowsPage.evaluate(() => {
      const heading = document.getElementById('heading'), view = document.getElementById('count');
      const tools = document.querySelector('header .tools').getBoundingClientRect();
      return { titleWidth: heading.clientWidth, titleFullWidth: heading.scrollWidth,
        viewRight: view.getBoundingClientRect().right, toolsLeft: tools.left, toolsRight: tools.right, viewport: innerWidth };
    });
    for (const width of [280, 360, 720, 1120]) {
      await windowsPage.setViewportSize({ width, height: 620 });
      for (const view of ['all', 'desk', 'today', 'upcoming', 'done']) {
        await windowsPage.evaluate(view => testState.menu(`view:${view}`), view);
        const geometry = await headerGeometry();
        // The header is the title bar here, with window buttons; at the 280px minimum a long
        // view name may end in an ellipsis, but nothing overlaps. At 360px, "All Completed" may
        // too while the grouping and display buttons still show in the narrow header.
        const crowded = width < 520 && view === 'done' && await windowsPage.locator('#group').isVisible();
        if (width >= 360 && !crowded) assert.ok(geometry.titleWidth >= geometry.titleFullWidth, `Windows ${view} title is truncated at ${width}px`);
        assert.ok(geometry.viewRight <= geometry.toolsLeft && geometry.toolsRight <= width, `Windows header controls overlap at ${width}px`);
      }
    }
    assert.equal(await windowsPage.locator('#win-controls').isVisible(), true);
    assert.equal(await windowsPage.locator('#app-menu').isVisible(), true);
    await windowsPage.locator('#app-menu').click();
    assert.equal(await windowsPage.evaluate(() => testState.calls.some(c => c.cmd === 'show_app_menu')), true);
    await windowsPage.locator('#sidebar-button').click();
    await windowsPage.locator('#add-list').click();
    await windowsPage.locator('#new-list-name').fill('Website refresh and launch planning');
    await windowsPage.locator('#new-list-name').press('Enter');
    for (const width of [280, 360, 720, 1120]) {
      await windowsPage.setViewportSize({ width, height: 620 });
      const geometry = await headerGeometry();
      assert.ok(geometry.viewRight <= geometry.toolsLeft && geometry.toolsRight <= width);
      if (width === 360) assert.ok(geometry.toolsLeft - geometry.viewRight <= 8, 'Windows list titles should use the available title-bar width');
      // With the sidebar open its color runs up through the title bar and the title starts over the
      // list, so at 720px a very long list name may end in an ellipsis; a wide window shows it whole.
      if (width >= 1120) assert.equal(geometry.titleWidth, geometry.titleFullWidth, 'A wide Windows window should show the whole list title');
    }
    // A narrow header drops the grouping and display buttons so the title keeps its room, as in
    // TinyNotes; the View menu still opens both.
    for (const [width, shown] of [[420, false], [519, false], [520, true]]) {
      await windowsPage.setViewportSize({ width, height: 620 });
      assert.equal(await windowsPage.locator('#group').isVisible(), shown, `Grouping button at ${width}px`);
      assert.equal(await windowsPage.locator('#display').isVisible(), shown, `Display button at ${width}px`);
    }
    await windowsPage.setViewportSize({ width: 420, height: 620 });
    await windowsPage.evaluate(() => testState.menu('grouping'));
    assert.equal(await windowsPage.locator('#group-menu').isVisible(), true);
    await windowsPage.keyboard.press('Escape');
    await windowsPage.evaluate(() => testState.menu('display'));
    const displayBox = await windowsPage.locator('#display-menu').boundingBox();
    assert.ok(displayBox && displayBox.x >= 0 && displayBox.x + displayBox.width <= 420, 'Display properties open inside a narrow window');
    await windowsPage.keyboard.press('Escape');
    await windowsContext.close();
    const actionTask = actions.locator('.task[data-task-id="1"]');
    const actionLine = actionTask.locator(':scope > .line');
    const more = actionLine.locator('.more');
    await actions.mouse.move(0, 0);
    assert.equal(await opacity(more), '0');
    const beforeText = await actionLine.locator('.text').boundingBox();
    await actionLine.hover();
    assert.equal(await opacity(more), '1');
    assert.equal(await opacity(actionLine.locator('.prio')), '1');
    assert.deepEqual(await actionLine.locator('.text').boundingBox(), beforeText);
    await more.click();
    const overflowLabels = await actions.locator('#task-menu button:not([hidden])').allTextContents();
    assert.equal(await actionLine.getAttribute('aria-expanded'), 'false');
    assert.equal(await actions.locator('#task-menu button:not([hidden]) svg').count(), overflowLabels.length);
    await actions.keyboard.press('End');
    assert.equal(await actions.locator('#task-menu .delete').evaluate(el => el === document.activeElement), true);
    await actions.keyboard.press('Home');
    await actions.keyboard.press('Escape');
    assert.equal(await actionLine.evaluate(el => el === document.activeElement), true);
    assert.equal(await more.getAttribute('aria-expanded'), 'false');
    await actionLine.click({ button: 'right' });
    assert.deepEqual(await actions.locator('#task-menu button:not([hidden])').allTextContents(), overflowLabels);
    await actions.locator('header').click({ position: { x: 2, y: 2 } });
    assert.equal(await actions.locator('#task-menu').isVisible(), false);
    await actionLine.focus();
    await actions.keyboard.press('Shift+F10');
    assert.equal(await actions.locator('#task-menu').isVisible(), true);
    await actions.keyboard.press('Escape');
    await actionTask.locator('.title-text').click();
    assert.equal(await actionTask.locator('textarea').evaluate(el => el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }))), true);
    assert.equal(await actions.locator('#task-menu').isVisible(), false);
    await actionTask.locator('textarea').fill('Edited before opening actions');
    await more.click();
    await actions.locator('#task-menu').waitFor({ state: 'visible' });
    assert.equal(await actions.evaluate(() => testState.tasks[0].title), 'Edited before opening actions');
    await actions.keyboard.press('Escape');
    await taskAction(actions, actionTask, 'set-prio');
    await actions.locator('#prio-menu button[data-p="0"]').click();
    assert.equal(await actions.evaluate(() => testState.tasks[0].priority), 0);
    await taskAction(actions, actionTask, 'set-due');
    await actions.locator('#due-menu [data-quick="1"]').click();
    assert.ok(await actions.evaluate(() => testState.calls.some(c => c.cmd === 'set_due' && c.args.id === 1)));
    await actions.evaluate(() => { testState.tasks[0].link = 'https://example.com/conversation'; testState.emit(); });
    await taskAction(actions, actionTask, 'open-link');
    assert.ok(await actions.evaluate(() => testState.calls.some(c => c.cmd === 'open_link' && c.args.id === 1)));
    await actions.setViewportSize({ width: 280, height: 240 });
    await actionLine.click({ button: 'right', position: { x: 260, y: 30 } });
    const menuBounds = await actions.locator('#task-menu').boundingBox();
    assert.ok(menuBounds.x >= 0 && menuBounds.y >= 0 && menuBounds.x + menuBounds.width <= 280 && menuBounds.y + menuBounds.height <= 240);
    await actions.keyboard.press('Escape');
    await actions.setViewportSize({ width: 360, height: 520 });
    await actionLine.focus();
    await actions.keyboard.press('Enter');
    await actions.evaluate(() => { tinyThemes.select('solarized'); tinyThemes.setMode('light'); });
    await actionLine.hover();
    await more.click();
    await actions.screenshot({ path: '/tmp/tinytasks-task-menu.png', animations: 'disabled' });
    await actions.keyboard.press('Escape');
    const entryPage = await context.newPage();
    entryPage.on('pageerror', e => errors.push(e.message));
    await entryPage.goto(url);
    await entryPage.setViewportSize({ width: 360, height: 520 });
    await entryPage.locator('#add').click();
    const entry = entryPage.getByRole('textbox', { name: 'New task', exact: true });
    const oneLine = (await entry.boundingBox()).height;
    const longTitle = 'Review the onboarding checklist and confirm that every new teammate can access their workspace before the next team meeting';
    await entry.pressSequentially(longTitle);
    const wideHeight = (await entry.boundingBox()).height;
    assert.ok(wideHeight > oneLine * 2);
    await entryPage.setViewportSize({ width: 280, height: 520 });
    await entryPage.waitForFunction(h => document.getElementById('new-title').getBoundingClientRect().height > h, wideHeight);
    assert.equal(await entry.evaluate(el => el.scrollWidth <= el.clientWidth + 1 && el.scrollHeight <= el.clientHeight + 1), true);
    await entryPage.screenshot({ path: '/tmp/tinytasks-wrapping-entry.png' });
    await entry.fill('Short');
    assert.ok((await entry.boundingBox()).height <= oneLine + 1);
    await entry.fill('x'.repeat(250));
    assert.equal(await entry.evaluate(el => el.scrollWidth <= el.clientWidth + 1), true);
    await entry.fill(longTitle);
    await entry.evaluate(el => el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', isComposing: true, bubbles: true, cancelable: true })));
    assert.equal(await entryPage.evaluate(() => testState.calls.filter(c => c.cmd === 'add_task').length), 0);
    await entry.press('Enter');
    await entryPage.waitForFunction(() => testState.tasks.some(t => t.title.startsWith('Review the onboarding')));
    assert.equal(await entry.inputValue(), '');
    assert.ok((await entry.boundingBox()).height <= oneLine + 1);
    await entry.press('Escape');
    assert.equal(await entryPage.evaluate(() => testState.calls.filter(c => c.cmd === 'add_task').length), 1);
    await entryPage.locator('#add').click();
    await entry.fill('Discard this draft');
    await entry.press('Escape');
    assert.equal(await entryPage.evaluate(() => testState.calls.filter(c => c.cmd === 'add_task').length), 1);
    const entryParent = entryPage.locator('.task[data-task-id="1"]');
    await taskAction(entryPage, entryParent, 'first-subtask');
    const childEntry = entryPage.getByRole('textbox', { name: 'New subtask', exact: true });
    await childEntry.fill(longTitle);
    assert.ok((await childEntry.boundingBox()).height > oneLine * 2);
    assert.equal(await childEntry.evaluate(el => el.scrollWidth <= el.clientWidth + 1 && el.scrollHeight <= el.clientHeight + 1), true);
    await childEntry.press('Enter');
    await entryPage.waitForFunction(() => testState.tasks.some(t => t.parent_id === 1 && t.title.startsWith('Review the onboarding')));
    await childEntry.press('Escape');
    await page.keyboard.press('Meta+,');
    assert.equal(await page.evaluate(() => testState.calls.some(c => c.cmd === 'open_settings')), true);
    assert.equal(await page.locator('#main').isVisible(), true, 'Opening Settings must leave the task list visible');
    const settingsUrl = pathToFileURL(path.resolve(__dirname, '../ui/settings.html')).href;
    const appearance = await context.newPage();
    appearance.on('pageerror', e => errors.push(e.message));
    await appearance.goto(settingsUrl);
    await appearance.evaluate(() => { localStorage.removeItem('theme'); localStorage.removeItem('appearance'); });
    await appearance.reload();
    const themeNote = await context.newPage();
    await themeNote.goto(`${url}?task=1`);
    assert.equal(await appearance.locator('.settings-window').isVisible(), true);
    await appearance.click('.settings-nav [data-section="about"]');
    // Our other apps: the other two, Download until installed, then Open.
    assert.deepEqual(await appearance.$$eval('#other-apps b', b => b.map(x => x.textContent)), ['TinyNotes', 'TimeCal']);
    assert.deepEqual(await appearance.$$eval('#other-apps button', b => b.map(x => x.textContent)), ['Download ↗', 'Download ↗']);
    await appearance.click('#other-apps .tinynotes button');
    assert.equal(await appearance.evaluate(() => testState.openedApp), 'tinynotes');
    await appearance.evaluate(() => { testState.tinynotesInstalled = true; window.dispatchEvent(new Event('focus')); });
    await appearance.waitForFunction(() => document.querySelector('#other-apps .tinynotes button').textContent === 'Open');
    for (const destination of ['source']) {
      await appearance.locator(`[data-about-link="${destination}"]`).click();
      assert.equal(appearance.url(), settingsUrl, 'About links must open externally, not replace the task list');
      assert.equal(await appearance.evaluate(destination => window.testState.calls.some(call =>
        call.cmd === 'open_about_link' && call.args.destination === destination), destination), true);
    }
    await appearance.click('.settings-nav [data-section="general"]');
    const trayBox = appearance.locator('#show-tray');
    assert.equal(await trayBox.isChecked(), true, 'The tray icon is on by default');
    await trayBox.click();
    assert.equal(await appearance.evaluate(() => testState.showTray), false, 'Turning the tray off must reach the app');
    await trayBox.click();
    assert.equal(await appearance.evaluate(() => testState.showTray), true);
    await appearance.click('.settings-nav [data-section="appearance"]');
    assert.equal(await appearance.getByRole('radio').count(), 15, '3 modes and 12 themes');
    assert.equal(await appearance.locator('.theme-card:has-text("Snowfall") .theme-kind').textContent(), 'Holiday');
    await appearance.click('.settings-nav [data-section="agents"]');
    assert.equal(await appearance.locator('#assistants .assistant-apps .assistant-row').count(), 2, 'only AI apps found on this computer');
    await appearance.click('.settings-nav [data-section="appearance"]');
    assert.equal(await appearance.getByRole('radio', { name: 'Auto', exact: true }).isChecked(), true);
    const selectTheme = async id => appearance.locator(`.theme-card:has(input[value="${id}"])`).click();
    const selectMode = async mode => appearance.locator(`.appearance-mode:has(input[value="${mode}"])`).click();
    for (const mode of ['light', 'dark']) {
      await selectMode(mode);
      for (const id of await appearance.evaluate(() => tinyThemes.catalog.map(t => t.id))) {
        await selectTheme(id);
        assert.equal(await appearance.locator('html').getAttribute('data-theme'), id);
        assert.equal(await appearance.locator('html').getAttribute('data-scheme'), mode);
        await themeNote.waitForFunction(({id,mode}) => document.documentElement.dataset.theme === id && document.documentElement.dataset.scheme === mode, {id,mode});
        assert.equal(await appearance.locator(`input[value="${id}"]`).isChecked(), true);
      }
    }
    await selectTheme('solarized');
    await selectMode('light');
    assert.equal(await appearance.evaluate(() => getComputedStyle(document.body).backgroundColor), 'rgb(255, 251, 239)');
    await appearance.keyboard.press('Meta+w');
    assert.equal(await appearance.evaluate(() => testState.calls.some(c => c.cmd === 'close_settings')), true);
    await appearance.reload();
    assert.equal(await appearance.locator('html').getAttribute('data-theme'), 'solarized');
    assert.equal(await appearance.locator('html').getAttribute('data-appearance'), 'light');
    await appearance.emulateMedia({ colorScheme: 'dark' });
    assert.equal(await appearance.evaluate(() => getComputedStyle(document.body).backgroundColor), 'rgb(255, 251, 239)');
    await selectMode('dark');
    await appearance.locator('.settings-body').evaluate(el => { el.scrollTop = 0; });
    await appearance.screenshot({ path: '/tmp/tinytasks-theme-settings.png' });
    await appearance.setViewportSize({ width: 280, height: 240 });
    await selectTheme('midnight');
    assert.equal(await appearance.evaluate(() => document.querySelector('.settings-body').scrollWidth <= innerWidth), true);
    await appearance.getByRole('radio', { name: 'Midnight', exact: true }).focus();
    await appearance.keyboard.press('ArrowLeft');
    assert.equal(await appearance.locator('html').getAttribute('data-theme'), 'forest');
    await appearance.evaluate(() => { testState.calls.length = 0; });
    await appearance.keyboard.press('Escape');
    assert.equal(await appearance.evaluate(() => testState.calls.some(c => c.cmd === 'close_settings')), true);
    await selectTheme('midnight');
    await selectMode('auto');
    await appearance.emulateMedia({ colorScheme: 'light' });
    await appearance.waitForFunction(() => getComputedStyle(document.body).backgroundColor === 'rgb(253, 252, 255)');
    await appearance.emulateMedia({ colorScheme: 'dark' });
    await appearance.waitForFunction(() => getComputedStyle(document.body).backgroundColor === 'rgb(23, 28, 48)');
    assert.equal(await appearance.locator('html').getAttribute('data-theme'), 'midnight');
    for (const [legacy,theme,mode] of [['system','parchment','auto'],['parchment','parchment','light'],['solarized-light','solarized','light'],['solarized-dark','solarized','dark'],['paper','paper','light'],['forest','forest','dark'],['midnight','midnight','dark'],['unknown','parchment','auto']]) {
      await appearance.evaluate(legacy => { localStorage.removeItem('appearance'); localStorage.setItem('theme',legacy); },legacy);
      await appearance.reload();
      assert.equal(await appearance.locator('html').getAttribute('data-theme'),theme);
      assert.equal(await appearance.locator('html').getAttribute('data-appearance'),mode);
    }
    await appearance.evaluate(() => localStorage.setItem('appearance', '{invalid'));
    await appearance.reload();
    assert.equal(await appearance.locator('html').getAttribute('data-theme'), 'parchment');
    assert.equal(await appearance.locator('html').getAttribute('data-appearance'), 'auto');
    assert.equal(await appearance.evaluate(() => testState.calls.some(c => ['edit_task', 'set_done', 'set_priority', 'set_desk', 'delete_task'].includes(c.cmd))), false);
    await require('./handoff-interactions.cjs')(browser, installMock, url, errors);
    await require('./usability-interactions.cjs')(browser, installMock, url, errors);
    await require('./list-interactions.cjs')(browser, installMock, url, errors);
    await require('./sidebar-interactions.cjs')(browser, installMock, url, errors);
    await require('./desk-interactions.cjs')(browser, installMock, url, errors);
    await require('./scroll-interactions.cjs')(browser, installMock, url, errors);
    await require('./motion-interactions.cjs')(browser, installMock, url, errors);
    await require('./title-interactions.cjs')(browser, installMock, url, errors);
    assert.deepEqual(errors, []);
    console.log('PASS: display/group persistence, editing and retry, notes, subtasks, My desk, drag/keyboard order, grouping and ordering in both directions, per-view layouts, preference migration, progress, compact alignment, hover/focus controls, narrow layout, themes, settings keyboard access, theme persistence and note syncing, shared task menus, context-click and keyboard actions, growing task/subtask entry, resizing, and composition handling.');
  } finally { await browser.close(); }
})().catch(e => { console.error(e); process.exitCode = 1; });
