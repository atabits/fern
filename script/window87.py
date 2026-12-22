#!/usr/bin/env python3
"""Launch the isolated GPUI app in Xvfb. Only the demo window is captured."""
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
db_path = Path(os.environ['XDG_DATA_HOME']) / 'Fern Tabs Preview 4' / 'tasks.db'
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
    time.sleep(0.95)
    assert proc.poll() is None, 'preview exited'
    path = out / (name + '.jpg')
    sp.run(['import', '-window', wid, '-quality', '95', path], check=True, timeout=15)
    # Keep the original captures in the test artifact, without duplicating
    # megabytes of image bytes in the job logs.
    assert path.is_file() and path.stat().st_size > 1024
    print('Captured', name, path.stat().st_size)


# A second XDG directory starts with no demo rows, no tabs, pins or session.
# Use only the native task window to create and keep the first two projects.
clean_home = out.resolve() / 'blank-only'
clean_path = clean_home / 'Fern Tabs Preview 4' / 'tasks.db'
assert not clean_path.exists()
clean_env = {**os.environ, 'XDG_DATA_HOME': str(clean_home), 'FERN_UI_BLANK': '1'}

def clean_state():
    with sqlite3.connect(clean_path.as_uri() + '?mode=ro', uri=True) as db:
        items = dict(db.execute('SELECT name, id FROM lists'))
        saved = dict(db.execute("SELECT key, value FROM settings WHERE key LIKE 'project_tabs:%'"))
        opened = saved.get('project_tabs:open:v1', '').splitlines()
        assert db.execute('SELECT COUNT(*) FROM tasks').fetchone()[0] == 0
        return items, opened, saved

def click(x, y=27, button=1):
    xdo('mousemove', '--window', wid, x, y)
    time.sleep(0.15)
    xdo('click', button)
    time.sleep(0.45)
    xdo('mousemove', '--window', wid, 1080, 650)

def run_clean(stream):
    global wid, proc
    proc = sp.Popen([exe], env=clean_env, stdout=stream, stderr=sp.STDOUT)
    try:
        for _ in range(45):
            time.sleep(0.6)
            assert proc.poll() is None, 'blank profile launch failed'
            try:
                wid = xdo('search', '--onlyvisible', '--name', 'Fern Tabs Preview 4').splitlines()[0]
                break
            except (sp.CalledProcessError, IndexError):
                pass
        xdo('windowsize', wid, 1140, 720)
        xdo('windowfocus', wid)
        xdo('mousemove', '--window', wid, 1100, 670)
        capture('first-run')
        items, tabs, settings = clean_state()
        assert not items and not tabs and not settings, (items, tabs, settings)
        print('Verified real blank profile: no seeded projects, tasks, tabs, or pins')
        click(370)
        for name in ['Studio', 'Travel']:
            xdo('key', 'ctrl+t')
            time.sleep(0.6)
            xdo('type', '--delay', '55', name)
            time.sleep(0.55)
            xdo('key', 'Return')
            time.sleep(0.8)
            xdo('key', 'Return')
            time.sleep(0.95)
            capture('created-' + name)
            items, tabs, _ = clean_state()
            assert name in items and items[name] in tabs, (name, items, tabs)
        click(693, 27, 2)
        click(550, 27, 2)
        capture('clean-start')
        assert clean_state()[1] == []
        click(145, 103, 2)
        capture('auto-sections')
        click(550, 27, 2)
        capture('auto-section-back')
        assert clean_state()[1] == []
        click(145, 317)
        capture('auto-one')
        click(145, 354)
        capture('auto-switched')
        assert not clean_state()[1]
        click(145, 317, 2)
        capture('auto-two')
        assert clean_state()[1] == [items['Travel'], items['Studio']], clean_state()
        click(550, 27, 2)
        capture('auto-back')
        assert clean_state()[1] == [items['Travel']], clean_state()
        xdo('keydown', 'ctrl')
        try:
            click(145, 317)
        finally:
            xdo('keyup', 'ctrl')
        capture('auto-modified')
        assert clean_state()[1] == [items['Travel'], items['Studio']], clean_state()
        print('Verified clean sidebar replacement, explicit middle click, close and Ctrl-click')
        click(290)
        time.sleep(0.6)
        xdo('key', 'g', 'a')
        capture('all-clean')
        click(321)
        capture('all-retained')
        click(176)
        capture('all-back')
        main_id = wid
        for code, choice in [('never', 358), ('always', 325), ('auto', 291)]:
            prior = set(xdo('search', '--onlyvisible', '--name', '.*').splitlines())
            xdo('key', 'g', 's')
            time.sleep(1.5)
            settings = set(xdo('search', '--onlyvisible', '--name', '.*').splitlines()) - prior
            wid = next(item for item in settings if xdo('getwindowname', item).strip())
            xdo('windowfocus', wid)
            xdo('windowsize', wid, 900, 740)
            xdo('mousemove', '--window', wid, 30, 700)
            if code == 'never':
                capture('appearance')
            time.sleep(0.6)
            click(832, 255)
            if code == 'never':
                capture('mode-options')
            click(775, choice)
            time.sleep(0.5)
            with sqlite3.connect(clean_path.as_uri() + '?mode=ro', uri=True) as db:
                value = db.execute("SELECT value FROM settings WHERE key='appearance.project_tabs'").fetchone()
                assert value == (code,), (code, value)
            xdo('key', 'Escape')
            time.sleep(0.8)
            wid = main_id
            xdo('windowfocus', wid)
            capture('mode-' + code)
            assert clean_state()[1] == [items['Travel'], items['Studio']]
        print('Verified native Appearance menu changed all three modes and retained the open projects')
        xdo('key', 'ctrl+q')
        assert proc.wait(timeout=15) == 0
        _, tabs, prefs = clean_state()
        session = json.loads(prefs['project_tabs:session:v1'])
        assert session['section'] == session['active'] == 'all' and session['sidebar'] is False, session
        assert tabs == [items['Travel'], items['Studio']]
        print('Verified automatic tabs, hidden sidebar, return to All and settings')
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=10)

# A third, disposable snapshot of the built-in demo lets us compare the same
# board with a plain title, an explicit second tab and a single pin.
def run_focus(stream):
    global wid, proc
    home = out.resolve() / 'focus-only'
    profile = home / 'Fern Tabs Preview 4' / 'tasks.db'
    profile.parent.mkdir(parents=True)
    work = initial_tabs[0]
    personal = initial_tabs[1]
    with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as src, sqlite3.connect(profile) as db:
        src.backup(db)
        db.execute("DELETE FROM settings WHERE key LIKE 'project_tabs:%'")
        db.execute("INSERT INTO settings(key, value) VALUES('project_tabs:open:v1', ?)", (work,))
        state = json.dumps({'sidebar': True, 'active': 'list:' + work})
        db.execute("INSERT INTO settings(key, value) VALUES('project_tabs:session:v1', ?)", (state,))
    def inspect(expected):
        with sqlite3.connect(profile.as_uri() + '?mode=ro', uri=True) as db:
            assert db.execute('SELECT COUNT(*) FROM tasks').fetchone()[0] == initial_tasks
            items = dict(db.execute("SELECT key, value FROM settings WHERE key LIKE 'project_tabs:%'"))
            opened = items.get('project_tabs:open:v1', '').splitlines()
            assert opened == expected, (opened, expected)
            return items
    def launch():
        global wid, proc
        proc = sp.Popen([exe], env={**os.environ, 'XDG_DATA_HOME': str(home)}, stdout=stream, stderr=sp.STDOUT)
        for _ in range(45):
            time.sleep(0.55)
            assert proc.poll() is None, 'focus profile launch failed'
            try:
                wid = xdo('search', '--onlyvisible', '--name', 'Fern Tabs Preview 4').splitlines()[0]
                break
            except (sp.CalledProcessError, IndexError):
                pass
        xdo('windowsize', wid, 1140, 720)
        xdo('windowfocus', wid)
        xdo('mousemove', '--window', wid, 1100, 670)
    try:
        launch()
        capture('focus-work')
        inspect([work])
        click(145, 354)
        capture('focus-personal')
        assert inspect([])['project_tabs:recent:v1'].splitlines()[0] == personal
        click(145, 317, 2)
        capture('focus-two')
        inspect([personal, work])
        click(550, 27, 2)
        capture('focus-back')
        inspect([personal])
        xdo('key', 'ctrl+shift+t')
        time.sleep(0.7)
        inspect([personal, work])
        click(290)
        time.sleep(0.6)
        xdo('windowsize', wid, 640, 720)
        capture('focus-compact')
        xdo('key', 'ctrl+q')
        assert proc.wait(timeout=15) == 0
        saved = json.loads(inspect([personal, work])['project_tabs:session:v1'])
        assert saved['active'] == 'list:' + work and saved['sidebar'] is False, saved
        with sqlite3.connect(profile) as db:
            db.execute("UPDATE settings SET value=? WHERE key='project_tabs:open:v1'", (work,))
            db.execute("UPDATE settings SET value=? WHERE key='project_tabs:session:v1'", (state,))
            db.execute("INSERT OR REPLACE INTO settings(key, value) VALUES('project_tabs:pins:v1', ?)", (work,))
        launch()
        capture('focus-pin')
        assert inspect([work])['project_tabs:pins:v1'] == work
        xdo('key', 'ctrl+q')
        assert proc.wait(timeout=15) == 0
        print('Verified real board, single-page replacement, two tabs, collapse, reopen, narrow window and one pin')

        # One expanded pin is wider than two compact pins together. Move it
        # through both, restart the native application and reverse the move.
        with sqlite3.connect(profile) as db:
            settings = [('project_tabs:smart:v1', 'inbox\ntoday'),
                        ('project_tabs:session:v1', json.dumps({'sidebar': False, 'active': 'list:' + work}))]
            db.executemany('INSERT OR REPLACE INTO settings(key, value) VALUES(?, ?)', settings)
        def shift_pin(start, end, name, expected):
            launch()
            capture(name + '-before')
            xdo('mousemove', '--window', wid, start, 28)
            time.sleep(0.25)
            xdo('mousedown', '1')
            try:
                for step in range(1, 16):
                    xdo('mousemove', '--window', wid, round(start + (end-start) * step / 15), 28)
                    time.sleep(0.065)
            finally:
                xdo('mouseup', '1')
            xdo('mousemove', '--window', wid, 1130, 690)
            capture(name + '-after')
            xdo('key', 'ctrl+q')
            assert proc.wait(timeout=15) == 0
            prefs = inspect([work])
            saved = json.loads(prefs['project_tabs:session:v1'])
            assert saved['layout']['pinned'] == expected, saved
            assert saved['active'] == 'list:' + work and prefs['project_tabs:pins:v1'] == work
        shift_pin(271, 123, 'pin-left', ['list:' + work, 'inbox', 'today'])
        shift_pin(171, 319, 'pin-right', ['inbox', 'today', 'list:' + work])
        print('Verified native expanded pin through both compact pins, restart and reverse')

        # One stationary pointer closes Inbox, Today and Work. Navigating to
        # Today and back changes the toolbar actions but must leave X in place.
        with sqlite3.connect(profile) as db:
            db.execute("DELETE FROM settings WHERE key LIKE 'project_tabs:%'")
            state = {'sidebar': False, 'active': 'inbox', 'section': 'today', 'kept_sections': ['inbox']}
            db.execute("INSERT INTO settings(key, value) VALUES('project_tabs:open:v1', ?)", ('\n'.join(initial_tabs),))
            db.execute("INSERT INTO settings(key, value) VALUES('project_tabs:session:v1', ?)", (json.dumps(state),))
        launch()
        xdo('windowsize', wid, 1340, 720)
        time.sleep(0.8)
        xdo('mousemove', '--window', wid, 236, 28)
        capture('close-inbox')
        for name in ('close-today', 'close-work', 'close-personal'):
            xdo('click', '1')
            capture(name)
        inspect(initial_tabs[1:])
        xdo('key', 'ctrl+q')
        assert proc.wait(timeout=15) == 0
        saved = json.loads(inspect(initial_tabs[1:])['project_tabs:session:v1'])
        assert saved['active'] == 'list:' + personal and not saved['section'] and not saved['kept_sections'], saved
        print('Verified three repeated native closes at the same pointer coordinates through Today')
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=10)

# Exercise the full and the clean profile even if one UI assertion fails.
clean_error = None
with (out / 'blank.log').open('w') as stream:
    try:
        run_clean(stream)
    except Exception as error:
        import traceback
        traceback.print_exc()
        clean_error = error
        print((out / 'blank.log').read_text(errors='replace')[-1800:])

focus_error = None
with (out / 'focus.log').open('w') as stream:
    try:
        run_focus(stream)
    except Exception as error:
        import traceback
        traceback.print_exc()
        focus_error = error
        print((out / 'focus.log').read_text(errors='replace')[-1800:])

with log.open('w') as stream:
    proc = sp.Popen([exe], stdout=stream, stderr=sp.STDOUT)
    try:
        for _ in range(40):
            time.sleep(1)
            if proc.poll() is not None or 'preview window mounted' in log.read_text(errors='replace'):
                break
        time.sleep(2)
        assert proc.poll() is None, 'preview crashed'
        wins = xdo('search', '--onlyvisible', '--name', 'Fern Tabs Preview 4').splitlines()
        assert wins and wins[0].isdigit()
        wid = wins[0]
        print('Window', wid, xdo('getwindowname', wid))
        xdo('windowsize', wid, 1140, 720)
        xdo('windowfocus', wid)
        xdo('mousemove', '--window', wid, 1100, 645)
        capture('board')

        def move(x, y=28):
            xdo('mousemove', '--window', wid, x, y)
            time.sleep(0.12)

        def drag(start, end, cancel=None, shots=False):
            move(start)
            xdo('mousedown', '1')
            try:
                direction = 1 if end > start else -1
                move(start + direction * 9)
                for i in range(1, 13):
                    move(round(start + (end - start) * i / 12), 28 + i % 4)
                    if shots and i in (2, 5, 10):
                        capture(f'drag-{i:02d}')
                assert snapshot() == (initial_tasks, initial_tabs), 'reorder was written before drop'
                if cancel == 'escape':
                    xdo('key', 'Escape')
                    time.sleep(0.35)
                if cancel == 'outside':
                    move(end, 235)
            finally:
                xdo('mouseup', '1')
            time.sleep(0.6)
            move(1100, 645)

        drag(319, 630, cancel='escape')
        capture('drag-cancel')
        assert snapshot() == (initial_tasks, initial_tabs), 'Escape changed the order'
        drag(319, 630, cancel='outside')
        assert snapshot() == (initial_tasks, initial_tabs), 'release in the board changed the order'
        drag(319, 630, shots=True)
        capture('drag-drop')
        assert snapshot() == (initial_tasks, initial_tabs[1:] + initial_tabs[:1]), 'wrong rightward drop'
        move(454)
        capture('cross-hover')
        # Use a separate gesture to restore the original order.
        move(634)
        xdo('mousedown', '1')
        try:
            for x in range(626, 305, -28):
                move(x)
        finally:
            xdo('mouseup', '1')
        time.sleep(0.65)
        move(1100, 645)
        capture('drag-back')
        assert snapshot() == (initial_tasks, initial_tabs), 'wrong leftward drop'
        print('Verified real pointer motion, two-way drops, Escape and outside cancellation in the native window')
        # Record the real synthetic Fern window, confined to its title and board
        # header on this throwaway Xvfb display. No other applications or profiles.
        if os.environ.get('GITHUB_ACTIONS') == 'true':
            assert db_path.resolve().is_relative_to(out.resolve() / 'demo-only')
            xdo('windowmove', wid, 0, 0)
            move(318)
            film = out / 'tab-gesture.mp4'
            ff = sp.Popen([
                'ffmpeg', '-loglevel', 'error', '-nostdin', '-f', 'x11grab',
                '-window_id', wid, '-video_size', '1140x160', '-draw_mouse', '1',
                '-framerate', '30', '-i', os.environ['DISPLAY'], '-t', '6',
                '-an', '-c:v', 'libx264', '-threads', '2', '-preset', 'veryfast',
                '-crf', '16', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', '-y', str(film)
            ])
            try:
                time.sleep(0.7)
                for start, end, expected in [
                    (318, 635, initial_tabs[1:] + initial_tabs[:1]), (635, 318, initial_tabs)
                ]:
                    move(start)
                    xdo('mousedown', '1')
                    started = time.monotonic()
                    try:
                        for i in range(85):
                            t = i / 84
                            time.sleep(max(0., started + t * 1.50 - time.monotonic()))
                            xdo('mousemove', '--window', wid, round(start + (end - start) * t * t * (3 - 2 * t)), 27)
                    finally:
                        xdo('mouseup', '1')
                    time.sleep(0.62)
                    assert snapshot() == (initial_tasks, expected), 'recorded pointer drop moved a wrong tab'
                assert ff.wait(timeout=12) == 0
            finally:
                if ff.poll() is None:
                    ff.terminate()
                    ff.wait(timeout=5)
            assert film.stat().st_size > 5000
            move(1100, 645)
            print('Verified and recorded native two-way project reordering', film.stat().st_size)

        # The narrow strip fits a single project. Park the pointer at either
        # edge without wheel input, then cancel or drop in the revealed slot.
        xdo('windowsize', wid, 640, 720)
        time.sleep(0.8)
        capture('drag-narrow')
        def edge(target, name, cancel=False):
            move(318)
            xdo('mousedown', '1')
            try:
                move(326 if target > 318 else 310)
                move(target)
                time.sleep(1.9)
                capture(name)
                if cancel:
                    xdo('key', 'Escape')
                    time.sleep(0.5)
            finally:
                xdo('mouseup', '1')
            time.sleep(0.65)
            move(590, 645)

        edge(394, 'drag-edge-cancel', True)
        assert snapshot() == (initial_tasks, initial_tabs)
        edge(394, 'drag-edge-right')
        assert snapshot() == (initial_tasks, initial_tabs[1:] + initial_tabs[:1]), 'right edge failed'
        edge(253, 'drag-edge-left')
        assert snapshot() == (initial_tasks, initial_tabs), 'left edge failed'
        print('Verified single-visible-tab autoscroll, cancel, right and left edge drop')
        xdo('windowsize', wid, 1140, 720)
        time.sleep(0.7)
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
        click(269)
        capture('today')
        click(541)
        capture('personal')
        click(452, 27, 3)
        capture('context')
        click(523, 255)
        capture('closed-group')
        assert snapshot() == (initial_tasks, initial_tabs[1:2]), 'close others changed pins or left ordinary tabs open'
        click(628, 677)
        assert snapshot() == (initial_tasks, initial_tabs), 'group undo changed project tab order'
        print('Verified close others and single-step undo in the native context menu')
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
        xdo('type', '--delay', '45', 'Review launch plan')
        time.sleep(0.45)
        click(610, 4)
        assert snapshot() == (initial_tasks, initial_tabs), 'caption click submitted a temporary editor'
        print('Verified that a window caption click keeps an unfinished Kanban task')
        click(454)
        capture('draft-indicator')
        click(310)
        capture('draft')
        assert snapshot() == (initial_tasks, initial_tabs)
        print('Verified closure, reopen at the same position, no new task on tab switch')
        # Escape on the board cancels the column editor. Keep it alive while
        # opening and dismissing global search, then leave via the tab strip.
        click(310)
        xdo('key', 'ctrl+k')
        capture('search')
        xdo('key', 'Escape')
        time.sleep(0.5)
        xdo('windowsize', wid, 640, 720)
        capture('compact')
        # Global search should return focus without another pointer action.
        xdo('key', 'ctrl+Tab')
        capture('middle')
        with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
            first = db.execute("SELECT value FROM settings WHERE key='project_tabs:recent:v1'").fetchone()[0].splitlines()[0]
            assert first == initial_tabs[1], 'Escape did not restore the focus after global search'
        xdo('key', 'ctrl+Tab')
        capture('overflow')
        click(481)
        capture('overflow-list')
        xdo('key', 'Escape')
        time.sleep(0.5)
        with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
            first = db.execute("SELECT value FROM settings WHERE key='project_tabs:recent:v1'").fetchone()[0].splitlines()[0]
            assert first == initial_tabs[-1], "Ctrl+Tab did not reach the hidden project"
            assert db.execute('SELECT COUNT(*) FROM lists').fetchone()[0] == 10
        print('Verified keyboard tab switch to the hidden rightmost project in a compact window')
        xdo('key', 'ctrl+q')
        capture('quit-compact')
        assert snapshot() == (initial_tasks, initial_tabs)
        xdo('key', 'Escape')
        time.sleep(0.5)
        xdo('windowsize', wid, 1140, 720)
        time.sleep(0.6)
        xdo('key', 'ctrl+q')
        capture('exit-draft')
        xdo('key', 'Return')
        capture('draft-return')
        assert snapshot() == (initial_tasks, initial_tabs), 'Return on quit submitted a task'
        with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
            recent = db.execute("SELECT value FROM settings WHERE key='project_tabs:recent:v1'").fetchone()[0].splitlines()
            assert recent[0] == initial_tabs[0], 'did not resume originating tab'
        click(600)
        time.sleep(0.4)
        xdo('key', 'ctrl+q')
        time.sleep(0.75)
        xdo('key', 'Tab')
        time.sleep(0.3)
        xdo('key', 'Return')
        assert proc.wait(timeout=20) == 0, 'unclean exit'
        print('Verified exit warning with a hidden board draft, Escape, resume with Enter, and explicit discard')
        with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
            raw = db.execute("SELECT value FROM settings WHERE key='project_tabs:session:v1'").fetchone()[0]
            session = json.loads(raw)
            assert session['active'] == 'list:' + initial_tabs[-1] and session['sidebar'] is False, session
            assert 'Review launch plan' not in raw
        print('Verified quit saved active tab and hidden sidebar without pending text')
        proc = sp.Popen([exe], stdout=stream, stderr=sp.STDOUT)
        for _ in range(30):
            time.sleep(1)
            if proc.poll() is not None:
                break
            try:
                wid = xdo('search', '--onlyvisible', '--name', 'Fern Tabs Preview 4').splitlines()[0]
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
        click(222)
        capture('pinned-project')
        selected_project = initial_tabs[1]
        click(545)
        time.sleep(0.35)
        with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
            assert db.execute("SELECT value FROM settings WHERE key='project_tabs:recent:v1'").fetchone()[0].splitlines()[0] == selected_project
        click(79)
        capture('sidebar')
        # Opening two sidebar entries replaces a single transient slot. Double
        # click keeps a permanent tab. Neither operation should create data.
        def selected(name):
            with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
                id = db.execute('SELECT id FROM lists WHERE name=?', (name,)).fetchone()[0]
                first = db.execute("SELECT value FROM settings WHERE key='project_tabs:recent:v1'").fetchone()[0].splitlines()[0]
                assert first == id, (name, first, id)
                return id
        click(134, 468)
        selected('Книги')
        click(135, 545)
        selected('Маркетинг')
        capture('transient')
        assert snapshot() == (initial_tasks, initial_tabs), 'sidebar click appended a permanent tab'
        xdo('mousemove', '--window', wid, 136, 581)
        time.sleep(0.15)
        xdo('click', '--repeat', '2', '--delay', '140', '1')
        time.sleep(1.5)
        kept = selected('Ремонт')
        capture('kept')
        expected = initial_tabs + [kept]
        assert snapshot() == (initial_tasks, expected), 'double click did not keep exactly one tab'
        print('Verified real sidebar preview replacement and double click promotion')
        # Verification of an intentional create after a cancellation in the first process.
        xdo('key', 'ctrl+t')
        time.sleep(0.7)
        xdo('type', '--delay', '50', 'Design room')
        time.sleep(0.6)
        xdo('key', 'Return')
        time.sleep(0.8)
        with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
            assert db.execute('SELECT COUNT(*) FROM lists').fetchone()[0] == 10, 'created without confirmation'
        xdo('key', 'Return')
        capture('confirmed')
        with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
            new = db.execute("SELECT id FROM lists WHERE name='Design room'").fetchall()
            assert len(new) == 1, 'project not saved exactly once'
            assert snapshot() == (initial_tasks, expected + [new[0][0]])
        print('Verified explicit confirmation created one exact project name and a permanent tab')
        xdo('key', 'ctrl+q')
        assert proc.wait(timeout=15) == 0

        # Reuse only the temporary sample DB. No account or external configuration.
        assert db_path.is_relative_to(out.resolve() / 'demo-only')
        with sqlite3.connect(db_path) as db:
            for key, value in {'theme': 'dark', 'project_tabs:smart:v1': 'inbox',
                               'project_tabs:open:v1': '\n'.join(initial_tabs),
                               'project_tabs:session:v1': json.dumps({'active':'all','sidebar':False})}.items():
                assert db.execute('UPDATE settings SET value=? WHERE key=?', (value, key)).rowcount == 1
        proc = sp.Popen([exe], stdout=stream, stderr=sp.STDOUT)
        for _ in range(40):
            time.sleep(0.5)
            assert proc.poll() is None
            try:
                wid = xdo('search', '--onlyvisible', '--name', 'Fern Tabs Preview 4').splitlines()[0]
                break
            except (sp.CalledProcessError, IndexError):
                pass
        xdo('windowsize', wid, 1140, 720)
        xdo('windowfocus', wid)
        assert snapshot() == (initial_tasks, initial_tabs), 'dark profile fixture must restore all three projects'
        capture('all-dark')
        click(428)
        capture('retained-dark')
        selected('Работа')
        click(274)
        capture('return-dark')
        xdo('key', 'ctrl+t')
        capture('menu-dark')
        click(812, 344)
        capture('filter-dark')
        xdo('key', 'ctrl+Tab')
        time.sleep(0.6)
        selected('Работа')
        capture('filter-retained')
        # The previous All tab is still present before the new filter.
        click(390)
        capture('filter-return')
        xdo('key', 'ctrl+q')
        assert proc.wait(timeout=15) == 0
        with sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True) as db:
            session = json.loads(db.execute("SELECT value FROM settings WHERE key='project_tabs:session:v1'").fetchone()[0])
            ident = db.execute("SELECT id FROM filters WHERE name='К запуску'").fetchone()[0]
            assert session['section'] == session['active'] == 'filter:' + ident, session
            assert session['kept_sections'] == ['all'], session
            assert session['sidebar'] is False and 'К запуску' not in str(session)
            assert snapshot() == (initial_tasks, initial_tabs)
        print('Verified saved filter through +, return via tab, dark theme, ID-only session')
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=8)
            except sp.TimeoutExpired:
                proc.kill()
                proc.wait()
        print(log.read_text(errors='replace')[-2500:])

if clean_error is not None:
    raise clean_error
if focus_error is not None:
    raise focus_error
