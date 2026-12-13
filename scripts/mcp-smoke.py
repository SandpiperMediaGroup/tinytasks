"""Exercise the real MCP binary with isolated task and state folders.
Run after cargo build: python3 scripts/mcp-smoke.py [path to the tinytasks binary]
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

binary = Path(sys.argv[1] if len(sys.argv) > 1 else os.environ.get('TINYTASKS_SMOKE_BINARY', Path(__file__).resolve().parents[1] / 'target/debug/tinytasks'))
with tempfile.TemporaryDirectory(prefix='tinytasks-mcp-') as folder:
    task_file = Path(folder) / 'tasks.md'
    env = dict(os.environ, TINYTASKS_DATA_DIR=folder, TINYTASKS_FILE=str(task_file), TINYTASKS_NO_LAUNCH='1')
    process = subprocess.Popen([str(binary), 'mcp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env=env)
    sequence = 0

    def request(method, params):
        global sequence
        sequence += 1
        process.stdin.write(json.dumps(dict(jsonrpc='2.0', id=sequence, method=method, params=params)) + '\n')
        process.stdin.flush()
        response = json.loads(process.stdout.readline())
        assert 'error' not in response, response
        return response['result']

    def call(name, arguments, error=False):
        result = request('tools/call', dict(name=name, arguments=arguments))
        assert result['isError'] == error, result
        return result['content'][0]['text']

    def listed(**kwargs):
        return json.loads(call('list_tasks', kwargs))

    def find(task_id):
        for t in listed():
            if t['id'] == task_id:
                return t
            for s in listed(parent_id=t['id']):
                if s['id'] == task_id:
                    return s
        raise AssertionError(task_id)

    def update(task_id, **fields):
        t = find(task_id)
        fields.update(id=task_id, title_was=t['title'])
        if 'details' in fields:
            fields['details_was'] = t.get('details') or ''
        return call('update_task', fields)

    def remove(task_ids):
        return call('remove_tasks', dict(ids=task_ids, titles=[find(i)['title'] for i in task_ids]))

    try:
        request('initialize', dict(clientInfo=dict(name='codex-test'), protocolVersion='2025-06-18'))
        names = {t['name'] for t in request('tools/list', {})['tools']}
        assert {'reorder_subtasks', 'get_desk', 'suggest_desk', 'set_desk'} <= names
        assert {'list_stickies', 'open_sticky', 'move_sticky', 'arrange_stickies', 'stack_stickies', 'unstack_sticky', 'close_sticky', 'show_stickies'} <= names
        assert 'review_desk' not in names  # only the user in the app can accept a proposal
        call('add_tasks', dict(tasks=[dict(title='Billing launch', details='Parent notes')], chat='Launch', link='https://example.com/chat', ordered=True))
        parent = listed()[0]['id']
        call('add_tasks', dict(parent_id=parent, tasks=[dict(title='Create key', details='Use production'), dict(title='Add secret'), dict(title='Test checkout')]))
        children = listed(parent_id=parent)
        ids = [t['id'] for t in children]
        assert [t['position'] for t in children] == [0, 1, 2]
        assert all(t['parent_id'] == parent and t['chat'] == 'Launch' and t['link'] == 'https://example.com/chat' for t in children)
        assert children[0]['details'] == 'Use production'
        # A planner reads local day/work hours, then proposes existing IDs with desk-only times.
        desk = json.loads(call('get_desk', {}))
        assert desk['work_start'] == '09:00' and desk['work_end'] == '17:00'
        originals = listed()
        arrangement = dict(date=desk['date'], items=[dict(id=parent, start='09:00', duration=30), dict(id=ids[0], start='10:00')])
        assert 'waiting' in call('suggest_desk', arrangement).lower()
        pending = json.loads(call('get_desk', {}))
        assert pending['items'] == [] and pending['proposal']['agent'] == 'codex-test'
        assert pending['proposal']['items'][0]['duration'] == 30
        assert listed() == originals
        before = task_file.read_text()
        for bad in [dict(date='2000-01-01', items=arrangement['items']),
                    dict(date=desk['date'], items=[dict(id=9999, start='09:00')]),
                    dict(date=desk['date'], items=[dict(id=parent, start='25:00')]),
                    dict(date=desk['date'], items=[dict(id=parent, duration=20)]),
                    dict(date=desk['date'], items=[dict(id=parent), dict(id=parent)]),
                    dict(date=desk['date'], items=[dict(id=parent, fixed=True)])]:
            call('suggest_desk', bad, error=True)
            assert task_file.read_text() == before
        call('set_desk', dict(ids=[ids[0]]))
        shortcut = json.loads(call('get_desk', {}))
        assert shortcut['proposal']['id'] != pending['proposal']['id']
        assert shortcut['proposal']['items'] == [dict(id=ids[0], start=None, duration=None)]
        assert shortcut['items'] == [] and listed() == originals
        call('reorder_subtasks', dict(parent_id=parent, ids=ids[::-1]))
        assert [t['id'] for t in listed(parent_id=parent)] == ids[::-1]
        update(parent, ordered=False)
        assert [t['id'] for t in listed(parent_id=parent)] == ids[::-1]
        update(parent, ordered=True)
        before = task_file.read_text()
        call('reorder_subtasks', dict(parent_id=parent, ids=[ids[0], ids[0], ids[2]]), error=True)
        assert task_file.read_text() == before
        call('add_tasks', dict(parent_id=parent, tasks=[dict(title='Valid'), dict(title='Invalid', priority=9)]), error=True)
        assert task_file.read_text() == before
        call('add_tasks', dict(parent_id=ids[0], tasks=[dict(title='Too deep')]), error=True)
        assert task_file.read_text() == before
        call('add_tasks', dict(parent_id=parent, tasks=[dict(title='New agent step')]))
        call('reorder_subtasks', dict(parent_id=parent, ids=ids), error=True)
        assert len(listed(parent_id=parent)) == 4
        call('complete_tasks', dict(ids=[ids[0]]))
        assert next(t for t in listed() if t['id'] == parent)['status'] == 'open'
        assert next(t for t in listed(parent_id=parent) if t['id'] == ids[0])['status'] == 'done'
        call('complete_tasks', dict(ids=[parent]))
        assert all(t['status'] == 'done' for t in listed(parent_id=parent))
        call('add_tasks', dict(parent_id=parent, tasks=[dict(title='Reopens parent')]))
        assert next(t for t in listed() if t['id'] == parent)['status'] == 'open'
        update(parent, chat='Moved chat')
        assert all(t['chat'] == 'Moved chat' for t in listed(parent_id=parent))
        # Edits preserve the relationship and positional metadata on disk.
        # A stale read changes nothing: wrong title or wrong details are refused.
        before = task_file.read_text()
        call('update_task', dict(id=ids[1], title_was='Not this task', priority=1), error=True)
        call('update_task', dict(id=ids[1], title_was=find(ids[1])['title'], details='X', details_was='old guess'), error=True)
        call('update_task', dict(id=ids[1], details='X'), error=True)
        call('remove_tasks', dict(ids=[ids[0]], titles=['Not this task']))
        assert task_file.read_text() == before
        update(ids[1], title='Updated secret', details='New details', priority=1)
        assert next(t for t in listed(parent_id=parent) if t['id'] == ids[1])['details'] == 'New details'
        remove([ids[0]])
        assert len(listed(parent_id=parent)) == 4
        remove([parent])
        assert listed() == []
        print('PASS: real MCP desk discovery, review-only suggestions, timed arrangements, compatibility shortcut, atomic validation, unchanged tasks, creation, inherited context, ordering, completion, edits, and cascade deletion.')
    finally:
        process.stdin.close()
        process.wait(timeout=10)
