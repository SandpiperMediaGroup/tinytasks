// Header titles and the My Desk count. All and Completed read "All Tasks" and "All Completed" in the
// header, like TinyNotes' "All Notes". My Desk's count in the sidebar never turns into a "0" when the
// app checks for changes in the background: an empty desk shows no count, like every other view.
const assert = require('node:assert/strict');
module.exports = async (browser, installMock, url, errors) => {
  const context = await browser.newContext({ viewport: { width: 1000, height: 600 } });
  await context.addInitScript(installMock);
  const page = await context.newPage(); page.setDefaultTimeout(8000); page.on('pageerror', e => errors.push(e.message));
  try {
    await page.goto(url);
    await page.evaluate(() => { localStorage.clear(); localStorage.setItem('sidebar', '1'); });
    await page.reload(); await page.locator('.task').first().waitFor();
    const nav = label => page.locator('#primary-nav button').filter({ has: page.locator('.nav-label', { hasText: new RegExp(`^${label}$`) }) });
    const heading = () => page.locator('#heading').textContent();

    await nav('All').click(); await page.waitForFunction(() => document.querySelector('#heading').textContent === 'All Tasks');
    assert.equal(await heading(), 'All Tasks', 'All reads All Tasks in the header');
    await nav('Completed').click(); await page.waitForFunction(() => document.querySelector('#heading').textContent === 'All Completed');
    assert.equal(await heading(), 'All Completed', 'Completed reads All Completed in the header');
    assert.deepEqual(await page.locator('#primary-nav .nav-label').allTextContents(), ['My Desk', 'Today', 'Upcoming', 'All', 'Completed'], 'the sidebar keeps its short names');

    // The desk badge matches the sidebar's count, and goes blank, not "0", when the desk is empty.
    const deskCount = () => nav('My Desk').locator('.n').textContent();
    assert.equal(await deskCount(), '1');
    await page.evaluate(() => { testState.tasks.forEach(t => { t.mydesk = false; }); testState.emit(); });
    await page.waitForFunction(() => document.querySelector('#primary-nav .desk-lamp').parentElement.querySelector('.n').textContent === '');
    // Background checks that find nothing new still refresh the desk badge.
    for (let i = 0; i < 3; i++) { await page.evaluate(() => refresh()); await page.waitForTimeout(60); }
    assert.equal(await deskCount(), '', 'an empty desk shows no count, not 0');

    await nav('All').click();
    await page.locator('.task').first().waitFor();
    const task = page.locator('.task[data-task-id="1"]');
    const title = task.locator(':scope > .line .title-text');
    const body = task.locator('.body').first();
    const geometry = () => task.evaluate(el => ['.line', '.title', '.sub', '.row-status', '.body', '.subtask'].map(s => {
      const {x,y,width,height} = el.querySelector(s).getBoundingClientRect();
      return [s,x,y,width,height];
    }));
    // Derive a real pointer position from the rendered glyph, including wrapped lines.
    async function clickOffset(target, offset, expected = offset) {
      const point = await target.evaluate((el, offset) => {
        const range = document.createRange();
        range.setStart(el.firstChild, offset);
        range.collapse(true);
        const r = range.getBoundingClientRect();
        return [r.x, r.y + r.height / 2];
      }, offset);
      await page.mouse.click(...point);
      await page.locator('textarea:focus').waitFor();
      assert.deepEqual(await page.evaluate(() => [document.activeElement.selectionStart, document.activeElement.selectionEnd]), [expected, expected]);
    }
    const paste = (field, text) => field.evaluate((el, text) => {
      const clipboardData = new DataTransfer();
      clipboardData.setData('text/plain', text);
      return el.dispatchEvent(new ClipboardEvent('paste', { bubbles: true, cancelable: true, clipboardData }));
    }, text);
    const raw = '   First line\n\nSee [a brief](https://example.org/brief) then [two](https://example.org/two)\n\nLast line  \n';
    await page.evaluate(raw => {
      const parent = testState.tasks[0];
      parent.details = raw;
      parent.mydesk = true;
      testState.tasks.push({ ...parent, id: 3, parent_id: 1, title: 'First subtask', position: 0 });
      testState.emit();
    }, raw);
    await task.locator('.subtask').waitFor({state:'attached'});
    await task.locator(':scope > .line').press('Enter');
    assert.match(await task.locator('.due').first().getAttribute('title'), /^Due /);
    assert.equal(await page.locator('button[title]:not(.subtask-count), button [title], #note-handle[title]').count(), 0);
    for (const width of [1000, 480, 320]) {
      await page.setViewportSize({width,height:850});
      await page.mouse.move(0, 0);
      await page.locator('#add').focus();
      const before = await geometry();
      await clickOffset(title, 10);
      assert.deepEqual(await geometry(), before, `title edit at ${width}px`);
      const editor = task.locator('.edit-title');
      const rect = await editor.boundingBox(), controls = await task.locator('.row-hover-controls').first().boundingBox();
      assert.ok(rect.x + rect.width <= controls.x);
      await editor.press('Escape');
      assert.equal(await title.evaluate(el => document.activeElement === el), true);
      assert.deepEqual(await geometry(), before);
      const display = await body.textContent();
      for (const word of ['brief', 'Last']) {
        await clickOffset(body, display.indexOf(word) + 2, raw.indexOf(word) + 2);
        assert.equal(await task.locator('.edit-details').inputValue(), raw);
        if (word === 'Last') {
          assert.ok(await task.locator('.edit-details').evaluate(el => el.scrollHeight - el.scrollTop <= el.clientHeight + parseFloat(getComputedStyle(el).lineHeight) + 1), 'long URLs cannot hide the caret below the editor');
        }
        assert.deepEqual(await geometry(), before, `details edit at ${width}px`);
        assert.equal(await paste(task.locator('.edit-details'), 'one\ntwo'), true, 'details keep native paste');
        await page.keyboard.press('Control+Enter');
        assert.equal(await body.evaluate(el => document.activeElement === el), true);
        assert.deepEqual(await geometry(), before);
      }
    }
    assert.equal(await page.evaluate(() => testState.calls.some(c => c.cmd === 'edit_task')), false, 'opening an editor never rewrites whitespace');
    await clickOffset(task.locator('.subtask .title-text'), 4);
    await page.keyboard.press('Escape');
    assert.equal(await task.locator('.subtask .title-text:focus').count(), 1);
    await title.press('Enter');
    await page.locator('.edit-title').evaluate(el => el.setSelectionRange(0,7));
    assert.equal(await paste(page.locator('.edit-title'), 'Start\r\n  here'), false);
    assert.equal(await page.locator('.edit-title').inputValue(), 'Start here the payment flow');
    await page.keyboard.press('Control+z');
    assert.equal(await page.locator('.edit-title').inputValue(), 'Connect the payment flow');
    await page.locator('.edit-title').fill('');
    assert.ok(await page.locator('.edit-title').isVisible(), 'an empty title still has a caret');
    await page.keyboard.type('Replacement');
    await page.keyboard.press('Tab');
    await page.locator('.edit-title').waitFor({state:'detached'});
    assert.equal(await task.locator(':scope > .line .chat:focus').count(), 1, 'Tab keeps its destination');
    await page.setViewportSize({width:1000,height:700});
    await body.click();
    const ime = async field => {
      assert.equal(await field.evaluate(el => {
        for (const key of ['ArrowDown','ArrowUp','Enter',' ','Escape']) {
          for (const mode of [{isComposing:true},{keyCode:229}]) {
            if (!el.dispatchEvent(new KeyboardEvent('keydown', {key, ...mode, bubbles:true, cancelable:true}))) return false;
            if (document.activeElement !== el) return false;
          }
        }
        return true;
      }), true, 'candidate keys are native and leave focus alone');
    };
    await ime(page.locator('.edit-details'));
    await page.keyboard.press('Escape');
    await page.evaluate(() => openCommands());
    await ime(page.locator('#commands-input'));
    assert.equal(await page.locator('#commands-input').getAttribute('aria-activedescendant'), 'command-0');
    await page.keyboard.press('Escape');
    await page.locator('#add-list').click();
    await ime(page.locator('#new-list-name'));
    await page.keyboard.press('Escape');
    await task.locator('.chat').first().click();
    await page.locator('[data-new-list]').click();
    await ime(page.locator('#attribute-value'));
    await page.keyboard.press('Escape');
    await page.evaluate(() => openListDialog('rename', 'Later'));
    await ime(page.locator('#list-name'));
    await page.locator('#list-name').evaluate(el => {
      el.dispatchEvent(new CompositionEvent('compositionstart', {bubbles:true}));
      el.form.requestSubmit();
      el.closest('dialog').requestClose();
      el.dispatchEvent(new CompositionEvent('compositionend', {bubbles:true}));
    });
    assert.equal(await page.locator('#list-dialog').isVisible(), true);
    assert.equal(await page.evaluate(() => testState.calls.some(c => ['rename_list', 'create_list'].includes(c.cmd))), false);
    await page.keyboard.press('Escape');

    // Hold a write open until after the next submission and typing, without
    // Playwright refocusing the field between keystrokes.
    const hold = cmd => page.evaluate(cmd => { testState.holdNext = cmd; }, cmd);
    const release = fail => page.evaluate(fail => testState.release(fail), fail);
    const quick = page.locator('#new-title');
    await page.locator('#add').click();
    await hold('add_task');
    await paste(quick, 'First\n   task');
    assert.equal(await quick.inputValue(), 'First task');
    await page.keyboard.press('Enter');
    await page.keyboard.type('Second task');
    await page.keyboard.press('Enter');
    await page.keyboard.type('Third');
    assert.equal(await quick.inputValue(), 'Third');
    assert.equal(await page.evaluate(() => testState.calls.filter(c => c.cmd === 'add_task').length), 1);
    await release(false);
    await page.waitForFunction(() => testState.tasks.at(-1).title === 'Second task');
    assert.deepEqual(await page.evaluate(() => testState.tasks.slice(-2).map(t => t.title)), ['First task','Second task']);
    assert.equal(await quick.inputValue(), 'Third');
    await hold('add_task');
    await page.keyboard.press('Enter');
    await page.keyboard.type('Fourth');
    await release(true);
    const retry = page.locator('.retry-entry');
    assert.match(await retry.textContent(), /Third/);
    await retry.click();
    assert.equal(await quick.inputValue(), 'Fourth');
    assert.equal(await page.evaluate(() => testState.tasks.at(-1).title), 'Third');
    await hold('add_task');
    await page.keyboard.press('Enter');
    await page.keyboard.press('Escape');
    await page.evaluate(() => { testState.flushQuit(); });
    assert.equal(await page.evaluate(() => testState.quitAnswers), undefined, 'quit waits even when quick add closed');
    await release(true);
    await page.waitForFunction(() => testState.quitAnswers?.length === 1);
    assert.deepEqual(await page.evaluate(() => testState.quitAnswers), [false]);
    assert.match(await retry.textContent(), /Fourth/);
    await retry.click();
    await page.evaluate(() => testState.flushQuit());
    assert.deepEqual(await page.evaluate(() => testState.quitAnswers), [false, true]);
    assert.equal(await page.evaluate(() => testState.tasks.filter(t => t.title === 'Fourth').length), 1);

    // A delayed failure must retain its original list even if a different
    // quick-add box is now focused and still empty.
    await page.locator('#add').click();
    await hold('add_task');
    await quick.fill('Keep in Personal');
    await page.keyboard.press('Enter');
    await page.keyboard.press('Escape');
    await page.locator('#list-nav [data-chat="Later"] .nav-label').click();
    await page.locator('#add').click();
    await release(true);
    assert.match(await retry.textContent(), /Keep in Personal/);
    assert.equal(await quick.inputValue(), '');
    await retry.click();
    await page.waitForFunction(() => testState.tasks.at(-1).title === 'Keep in Personal');
    assert.equal(await page.evaluate(() => testState.tasks.at(-1).chat), '');
    await page.keyboard.press('Escape');
    await nav('All').click();
    await task.locator(':scope > .line').press('Enter');

    const sub = page.locator('.new-subtask textarea');
    await task.locator('.add-subtask').first().press('Enter');
    await hold('add_subtask');
    await paste(sub, 'Child\n one');
    assert.equal(await sub.inputValue(), 'Child one');
    await page.keyboard.press('Enter');
    await page.keyboard.type('Child two');
    await release(false);
    await page.waitForFunction(() => testState.tasks.at(-1).title === 'Child one');
    assert.equal(await sub.inputValue(), 'Child two');
    await page.keyboard.press('Enter');
    await page.keyboard.press('Escape');
    await sub.waitFor({state:'detached'});
    assert.deepEqual(await page.evaluate(() => testState.tasks.slice(-2).map(t => t.title)), ['Child one','Child two']);

    await nav('My Desk').click();
    await page.locator('#add').click();
    await hold('list');
    await quick.fill('First desk task');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => !!testState.release);
    await page.keyboard.type('Next desk task');
    assert.equal(await quick.inputValue(), 'Next desk task', 'a desk refresh never freezes the draft');
    await release(false);
    await page.locator('.desk-task .title-text').filter({ hasText: 'First desk task' }).waitFor();
    assert.equal(await quick.inputValue(), 'Next desk task');
    await page.keyboard.press('Escape');
    console.log('PASS: click offsets, stable edit layout, focus and Tab, title paste/undo, IME, tooltips, consecutive entry and save recovery.');
  } finally { await context.close(); }
};
