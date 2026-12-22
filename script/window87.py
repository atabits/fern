#!/usr/bin/env python3
"""Launch the isolated GPUI app in Xvfb. Only the demo window is captured."""
import base64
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
db_path = Path(os.environ['XDG_DATA_HOME']) / 'Fern Tabs Preview 2' / 'tasks.db'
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
        wins = xdo('search', '--onlyvisible', '--name', 'Fern Tabs Preview 2').splitlines()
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

        click(636)
        capture('menu')
        xdo('key', 'Escape')
        click(352)
        capture('personal')
        click(352, 27, 3)
        capture('context')
        xdo('key', 'Escape')
        click(986)
        capture('layout')
        xdo('key', 'Escape')
        click(520, 27, 2)
        capture('closed')
        click(510)
        capture('all')
        xdo('key', 'Escape')
        click(204)
        assert snapshot() == (initial_tasks, initial_tabs[:2])
        xdo('key', 'ctrl+shift+t')
        capture('restored')
        assert snapshot() == (initial_tasks, initial_tabs)
        click(210)
        click(320, 70)
        xdo('type', '--delay', '45', 'No accidental task')
        time.sleep(0.45)
        click(354)
        click(210)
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
        capture('overflow')
        with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
            first = db.execute("SELECT value FROM settings WHERE key='project_tabs:recent:v1'").fetchone()[0].splitlines()[0]
            assert first == initial_tabs[-1], "Ctrl+Tab did not reach the hidden project"
        print('Verified keyboard tab switch to the hidden rightmost project in a compact window')
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=8)
            except sp.TimeoutExpired:
                proc.kill()
                proc.wait()
        print(log.read_text(errors='replace')[-2500:])
