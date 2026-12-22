#!/usr/bin/env python3
"""Launch the isolated GPUI app in Xvfb. Only the demo window is captured."""
import base64
import json
import sqlite3
import os
from pathlib import Path
import subprocess as sp
import time

out = Path('dist/preview-window')
out.mkdir(exist_ok=True, parents=True)
exe = 'target/debug/fern'
os.environ['XDG_DATA_HOME'] = str(out.resolve() / 'demo-only')
os.environ['FERN_DATA_DIR'] = str(out.resolve() / 'do-not-use')
for _ in range(2):
    sp.run([exe, '--check-preview'], check=True, timeout=30)
assert not Path(os.environ['FERN_DATA_DIR']).exists()
log = out / 'app.log'
db_path = Path(os.environ['XDG_DATA_HOME']) / 'Fern Tabs Preview 3' / 'tasks.db'
assert db_path.is_file()

def snapshot():
    with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
        tasks = db.execute('SELECT COUNT(*) FROM tasks').fetchone()[0]
        tabs = db.execute("SELECT value FROM settings WHERE key = 'project_tabs:open:v1'").fetchone()[0].splitlines()
        return tasks, tabs


initial_tasks, initial_tabs = snapshot()
assert len(initial_tabs) == 3


def xdo(*args):
    return sp.check_output(['xdotool', *map(str, args)], text=True, timeout=10).strip()


def capture(name):
    time.sleep(1.5)
    assert proc.poll() is None, 'preview exited'
    path = out / (name + '.jpg')
    sp.run(['import', '-window', wid, '-quality', '88', path], check=True, timeout=15)
    data = base64.b64encode(path.read_bytes()).decode()
    print('::group::Demo image ' + name)
    for i in range(0, len(data), 4000):
        print('DEMO-' + name + '-' + str(i) + ' ' + data[i:i+4000])
    print('::endgroup::')


with log.open('w') as stream:
    proc = sp.Popen([exe], stdout=stream, stderr=sp.STDOUT)
    try:
        for _ in range(40):
            time.sleep(1)
            if proc.poll() is not None or 'preview window mounted' in log.read_text(errors='replace'):
                break
        time.sleep(2)
        assert proc.poll() is None, 'preview crashed'
        wins = xdo('search', '--onlyvisible', '--name', 'Fern Tabs Preview 3').splitlines()
        assert wins and wins[0].isdigit()
        wid = wins[0]
        print('Window', wid, xdo('getwindowname', wid))
        xdo('windowsize', wid, 1140, 720)
        xdo('windowfocus', wid)
        xdo('mousemove', '--window', wid, 1100, 645)
        capture('board')
        def click(x, y=27, button=1):
            xdo('mousemove', '--window', wid, x, y)
            time.sleep(0.15)
            xdo('click', button)
            time.sleep(0.45)
            xdo('mousemove', '--window', wid, 1080, 650)

        click(738)
        capture('menu')
        xdo('type', '--delay', '40', 'Design room')
        capture('create')
        xdo('key', 'Return')
        capture('dialog')
        assert (out / 'create.jpg').read_bytes() != (out / 'board.jpg').read_bytes(), 'search with a space dismissed the popup'
        assert (out / 'dialog.jpg').read_bytes() != (out / 'board.jpg').read_bytes(), 'missing creation dialog'
        xdo('key', 'Escape')
        time.sleep(0.4)
        assert snapshot() == (initial_tasks, initial_tabs)
        click(123)
        capture('inbox')
        click(173)
        capture('today')
        click(452)
        capture('personal')
        click(452, 27, 3)
        capture('context')
        xdo('key', 'Escape')
        click(986)
        capture('layout')
        xdo('key', 'Escape')
        click(620, 27, 2)
        capture('closed')
        click(610)
        capture('all')
        xdo('key', 'Escape')
        click(304)
        assert snapshot() == (initial_tasks, initial_tabs[:2]), 'close not reflected in local order'
        xdo('key', 'ctrl+shift+t')
        capture('restored')
        assert snapshot() == (initial_tasks, initial_tabs)
        click(310)
        click(320, 70)
        xdo('type', '--delay', '45', 'No accidental task')
        time.sleep(0.45)
        click(454)
        capture('draft-indicator')
        click(310)
        capture('draft')
        assert snapshot() == (initial_tasks, initial_tabs)
        print('Verified closure, reopen at the same position, no new task on tab switch')
        xdo('key', 'Escape')
        xdo('key', 'ctrl+k')
        capture('search')
        xdo('key', 'Escape')
        time.sleep(0.5)
        xdo('windowsize', wid, 640, 720)
        capture('compact')
        click(304)
        xdo('key', 'ctrl+Tab')
        capture('middle')
        xdo('key', 'ctrl+Tab')
        capture('overflow')
        with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
            first = db.execute("SELECT value FROM settings WHERE key='project_tabs:recent:v1'").fetchone()[0].splitlines()[0]
            assert first == initial_tabs[-1], "Ctrl+Tab did not reach the hidden project"
            assert db.execute('SELECT COUNT(*) FROM lists').fetchone()[0] == 10
        print('Verified keyboard tab switch to the hidden rightmost project in a compact window')
        xdo('key', 'ctrl+q')
        assert proc.wait(timeout=20) == 0, 'unclean exit'
        with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
            raw = db.execute("SELECT value FROM settings WHERE key='project_tabs:session:v1'").fetchone()[0]
            session = json.loads(raw)
            assert session['active'] == 'list:' + initial_tabs[-1] and session['sidebar'] is False, session
            assert 'No accidental task' not in raw
        print('Verified quit saved active tab and hidden sidebar without pending text')
        proc = sp.Popen([exe], stdout=stream, stderr=sp.STDOUT)
        for _ in range(30):
            time.sleep(1)
            if proc.poll() is not None:
                break
            try:
                wid = xdo('search', '--onlyvisible', '--name', 'Fern Tabs Preview 3').splitlines()[0]
                break
            except (sp.CalledProcessError, IndexError):
                pass
        assert proc.poll() is None, 'could not reopen'
        xdo('windowsize', wid, 1140, 720)
        xdo('windowfocus', wid)
        capture('reopened')
        # From Lisbon go back one project. This reaches Personal only if the main
        # application (without any preview redirection) restored the active tab.
        xdo('key', 'ctrl+shift+Tab')
        time.sleep(0.7)
        with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
            active = db.execute("SELECT value FROM settings WHERE key='project_tabs:recent:v1'").fetchone()[0].splitlines()[0]
            assert active == initial_tabs[1], 'wrong active project after cold launch'
        assert snapshot() == (initial_tasks, initial_tabs)
        print('Verified new process reopened Lisbon, Ctrl+Shift+Tab reached Personal, no live account')
        click(79)
        capture('sidebar')
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=8)
            except sp.TimeoutExpired:
                proc.kill()
                proc.wait()
        print(log.read_text(errors='replace')[-2500:])
