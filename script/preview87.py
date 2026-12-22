#!/usr/bin/env python3
"""Build-only harness for the #87 review branch. Never used by CI or releases on main."""
from pathlib import Path
import hashlib
import json
import os
import plistlib
import shutil
import sqlite3
import subprocess as sp
import sys
import tempfile
import time

APP = 'Fern Tabs Preview 4'
ID = 'io.github.atabits.fern.preview87.v4'
TARGET = 'aarch64-apple-darwin'
ROOT = Path(__file__).resolve().parents[1]
os.chdir(ROOT)


def replace(source, old, new):
    assert source.count(old) == 1, old
    return source.replace(old, new)


def span(source, begin, end, new):
    start = source.index(begin)
    stop = source.index(end, start)
    return source[:start] + new + source[stop:]


def prepare():
    # Force a new namespace even with an existing portable installation or FERN_DATA_DIR.
    paths = Path('crates/desktop_common/src/paths.rs')
    body = span(paths.read_text(), 'pub fn data_dir()', '/// Where temporary files', '''pub fn data_dir() -> Result<std::path::PathBuf> {
    Ok(dirs::data_dir().context("cannot determine the user data directory")?.join("Fern Tabs Preview 4"))
}

''')
    body = span(body, 'pub fn scratch_dir()', '/// Where attached files', '''pub fn scratch_dir() -> std::io::Result<std::path::PathBuf> {
    let cache = std::env::temp_dir().join("fern-tabs-preview87-v4");
    std::fs::create_dir_all(&cache)?;
    Ok(cache)
}

''')
    paths.write_text(body)
    source = Path('apps/desktop/src/main.rs')
    body = source.read_text()
    body = span(body, '/// The first start fills', '#[derive(Clone, Debug, Default, PartialEq, Eq)]',
                Path('script/preview87.rs').read_text() + '\n')
    body = replace(body, '    let cli = parse_cli_args(std::env::args().skip(1));', '''    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let cli = CliOptions {
        show_version: args.iter().any(|a| a == "--version"),
        safe_mode: true, ..Default::default()
    };''')
    body = replace(body, '    let store = Rc::new(store);', '''    if first_start {
        if std::env::var_os("FERN_UI_BLANK").is_some() {
            store.set_setting("locale", "ru")?;
            store.set_setting("last_started_version", env!("CARGO_PKG_VERSION"))?;
            store.set_setting("theme.light", "teal")?;
        } else {
            preview_projects(&store)?;
        }
    }
    anyhow::ensure!(matches!(store.sync_mode()?, fern_core::sync::SyncMode::Off), "Preview must be offline");
    if args.iter().any(|a| a == "--check-preview") {
        let lists = store.lists()?;
        let archived = fern_core::ListTree::build(&lists).effectively_archived_ids();
        let saved = task_ui::project_tabs::ProjectTabs::load(&store)?;
        let shortcuts = saved.visible(&lists, &archived);
        let (row, closed) = saved.strip(&lists, &archived);
        let names = row.iter().filter_map(|id| lists.iter().find(|l| l.id == *id)).map(|l| l.name.as_str()).collect::<Vec<_>>();
        anyhow::ensure!(names == ["Fern", "Работа", "Личное", "Лиссабон"] && closed.is_empty());
        anyhow::ensure!(lists.len() == 10 && shortcuts.0.len() == 1 && shortcuts.1.len() == 3);
        anyhow::ensure!(store.setting("project_tabs:smart:v1")?.as_deref() == Some("inbox\\ntoday"));
        anyhow::ensure!(dir.ends_with("Fern Tabs Preview 4"));
        println!("Standalone profile verified: 10 projects / 4 project tabs / 2 smart pins / sync off");
        return Ok(());
    }
    let store = Rc::new(store);''')
    body = span(body, '    if first_start && let Err(err) = add_welcome_tasks', '    let zoom = ', '')
    body = span(body, '    app.on_reopen(', '    app.run(move', '')
    body = span(body, '        // Run independently of network update checks', '        let window_bounds =', '')
    body = span(body, '        // Fern keeps the data on this device only', '        AppView::register_window_actions', '')
    body = span(body, '        updater::set_before_restart_hook(', '        cx.activate(true);', '')
    for line in [
        '    let plugin_db_path = db_path.clone();',
        '        desktop_common::cloud_vault::bootstrap_os_keychain(cx);',
        '        init_plugin_host(safe_mode, plugin_db_path, locale.code(), cx);',
        '        let store_for_hotkeys = store.clone();',
        '        let store_for_tray = store.clone();',
        '        let store_for_themes = store.clone();',
        '        let store_for_maint = store.clone();',
        '        let tray_rx = tray::prepare_channel();',
        '                tray::init(window, &store, cx);',
    ]:
        body = replace(body, line + '\n', '')
    body = replace(body, '                touch::init(window, cx);', '''                touch::init(window, cx);
                window.set_window_title("Fern Tabs Preview 4 · #87");''')
    body = replace(body, '        cx.activate(true);', '''        println!("preview window mounted");
        cx.activate(true);''')
    body = replace(body, 'app_id: Some(desktop_common::app_id()),', 'app_id: Some("io.github.atabits.fern.preview87.v4".into()),')
    body = replace(body, '    let ipc_rx = instance_guard.take_receiver();', '    let _ipc_rx = instance_guard.take_receiver();')
    body = span(body, '    let safe_mode_setting = store', '    let initial_link = cli.deep_link;', '')
    source.write_text(body)
    # Keep the real shell, task pane, keymap, search and persistence. Settings/account
    # screens cannot be used to connect this review-only profile to a live account.
    source = Path('apps/desktop/src/app_view.rs')
    body = source.read_text()
    body = replace(body, '        reminders::start(this.store.clone(), window.window_handle(), cx);', '')
    body = replace(body, '        this.start_sync(cx);', '')
    body = span(body, '    fn sync_or_sign_in(', '    pub(crate) fn open_settings_page(', '''    fn sync_or_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(None, window, cx);
    }

''')
    if sys.platform.startswith('linux'):
        # Exercise the real Appearance page and desktop subscription offline.
        body = replace(body, '        self.open_settings_at(notes, None, window, cx);',
                       '        self.open_settings_at(notes, Some(settings_window::Page::Appearance), window, cx);')
        settings = Path('crates/settings_ui/src/settings_ui.rs')
        settings.write_text(replace(settings.read_text(), '        let changed = self.page != page;',
                                   '        if page != Page::Appearance { return; }\n        let changed = self.page != page;'))
        bridge = Path('apps/desktop/src/settings_window.rs')
        bridge.write_text(replace(bridge.read_text(), '    let (host, _) = build_host_with_plugins(store.clone(), sync_now, cx);',
                                  '    let host = SettingsHost::noop(cx);'))
    else:
        body = span(body, '    fn open_settings_at(', '    /// Opens a task from a ', '''    fn open_settings_at(&mut self, _: Option<Rc<ReleaseNotes>>, _: Option<settings_window::Page>,
        window: &mut Window, cx: &mut Context<Self>) {
        self.account_menu_open = false;
        let prompt = window.prompt(gpui::PromptLevel::Info, "Fern Tabs Preview 4 · #87",
            Some("Демо работает на отдельном профиле. Настройки аккаунта и синхронизация отключены."),
            &["OK"], cx);
        cx.spawn(async move |_, _| { let _ = prompt.await; }).detach();
        cx.notify();
    }

''')
    source.write_text(body)
    print("Prepared isolated Fern project tabs review build")


def run(*command, **options):
    return sp.run([str(arg) for arg in command], check=True, text=True, **options)


def check_profile(exe, base):
    # Run twice through the signed executable, with a sentinel for the standard profile.
    normal = base / 'must-not-be-used'
    env = {**os.environ, 'FERN_DATA_DIR': str(normal)}
    for _ in range(2):
        run(exe, '--check-preview', env=env, timeout=60)
    assert not normal.exists(), 'override was used'
    profile = Path.home() / 'Library/Application Support' / APP / 'tasks.db'
    assert profile.is_file()
    with sqlite3.connect(f'file:{profile}?mode=ro', uri=True) as db:
        settings = dict(db.execute("SELECT key, value FROM settings WHERE key IN ('demo_start_project', 'project_tabs:pins:v1', 'project_tabs:open:v1', 'locale')"))
        assert settings['locale'] == 'ru'
        assert settings['project_tabs:open:v1'].splitlines()[0] == settings['demo_start_project']
        assert settings['project_tabs:pins:v1'] != settings['demo_start_project']
    return env


def launch(exe, base, env, filename='Fern-87.png'):
    # Capture only this demo's own window on the isolated CI runner. Some hosted
    # macOS runners lack Metal or screen recording. Report that limitation separately.
    log = base / 'launch.log'
    with log.open('w') as output:
        proc = sp.Popen([str(exe)], stderr=sp.STDOUT, stdout=output, env=env)
        try:
            for _ in range(45):
                time.sleep(1)
                if proc.poll() is not None or 'preview window mounted' in log.read_text(errors='replace'):
                    break
            mounted = 'preview window mounted' in log.read_text(errors='replace')
            if not mounted or proc.poll() is not None:
                print(log.read_text(errors='replace')[-3500:])
                print('::warning::macOS runner did not mount the demo window')
                return
            print('Native macOS preview window mounted', filename)
            time.sleep(2)
            swift = '''
import CoreGraphics
import Foundation
let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
for item in windows where (item[kCGWindowOwnerPID as String] as? Int) == PID_VALUE {
    if (item[kCGWindowLayer as String] as? Int) == 0, let id = item[kCGWindowNumber as String] as? Int {
        print(id)
        break
    }
}
'''.replace('PID_VALUE', str(proc.pid))
            wid = run('swift', '-e', swift, capture_output=True, timeout=60).stdout.strip()
            if wid.isdigit() and proc.poll() is None:
                dest = Path('dist/preview-window')
                dest.mkdir(parents=True, exist_ok=True)
                run('screencapture', '-x', '-o', '-l', wid, dest / filename, timeout=15)
                print('Captured the demo app window', filename)
            else:
                print('::warning::The runner cannot expose the GPUI preview window')
        except (sp.CalledProcessError, sp.TimeoutExpired) as err:
            print('::warning::Window capture unavailable: ' + str(err)[:200])
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except sp.TimeoutExpired:
                    proc.kill()
                    proc.wait()


def capture_all_tasks(exe, base, env):
    # Exercise the same shell with an open sidebar, one smart pin and four projects.
    # This CI-only profile is restored before checking the mounted DMG.
    profile = Path.home() / 'Library/Application Support' / APP / 'tasks.db'
    assert profile.is_file() and APP == 'Fern Tabs Preview 4'
    with sqlite3.connect(profile) as db, sqlite3.connect(':memory:') as backup:
        db.backup(backup)
        values = dict(db.execute("SELECT key, value FROM settings WHERE key LIKE 'project_tabs:%'"))
        pins = values['project_tabs:pins:v1']
        projects = values['project_tabs:open:v1']
        assert pins and pins not in projects.splitlines()
        try:
            for mode in ['light', 'dark']:
                changes = {
                    'theme': mode,
                    'project_tabs:open:v1': projects + '\n' + pins,
                    'project_tabs:pins:v1': '',
                    'project_tabs:smart:v1': 'inbox',
                    'project_tabs:session:v1': json.dumps(dict(active='all', sidebar=True)),
                }
                for key, value in changes.items():
                    assert db.execute('UPDATE settings SET value=? WHERE key=?', (value, key)).rowcount == 1, key
                db.commit()
                launch(exe, base, env, 'Fern-87-All-' + mode + '.png')
        finally:
            db.rollback()
            backup.backup(db)
    print('Verified alternate captures used only the hosted sample profile')


def package(target):
    assert target == TARGET
    assert run('uname', '-m', capture_output=True).stdout.strip() == 'arm64'
    binary = Path('target') / target / 'release-fast/fern'
    arch = run('lipo', '-archs', binary, capture_output=True).stdout.strip()
    assert arch == 'arm64', arch
    print('Verified native architecture: ' + arch)
    version = run(binary, '--version', capture_output=True).stdout.strip().split(' ')[1]
    dist = Path('dist/preview-87')
    dist.mkdir(parents=True, exist_ok=True)
    number = os.environ.get('GITHUB_RUN_NUMBER', '1')
    name = f'Fern-87-preview-{number}-macOS-arm64.dmg'
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        stage = base / 'image'
        bundle = stage / (APP + '.app')
        app = bundle / 'Contents'
        exe = app / 'MacOS/fern'
        exe.parent.mkdir(parents=True)
        shutil.copy2(binary, exe)
        resources = app / 'Resources'
        resources.mkdir()
        icons = base / 'AppIcon.iconset'
        icons.mkdir()
        for size in [16, 32, 128, 256, 512]:
            for scale, suffix in [(1, ''), (2, '@2x')]:
                run('sips', '-z', size * scale, size * scale, 'assets/icon/icon-macos-1024.png', '--out',
                    icons / f'icon_{size}x{size}{suffix}.png', stdout=sp.DEVNULL)
        run('iconutil', '-c', 'icns', icons, '-o', resources / 'AppIcon.icns')
        info = dict(CFBundleDevelopmentRegion='ru', CFBundleName=APP, CFBundleDisplayName=APP,
                    CFBundleIdentifier=ID, CFBundleExecutable='fern', CFBundleIconFile='AppIcon',
                    CFBundlePackageType='APPL', CFBundleInfoDictionaryVersion='6.0',
                    CFBundleShortVersionString=version, CFBundleVersion=number,
                    LSApplicationCategoryType='public.app-category.productivity',
                    LSMinimumSystemVersion='11.0', NSHighResolutionCapable=True)
        (app / 'Info.plist').write_bytes(plistlib.dumps(info))
        run('plutil', '-lint', app / 'Info.plist')
        run('codesign', '--force', '--sign', '-', bundle)
        run('codesign', '--verify', '--deep', '--strict', '--verbose=2', bundle)
        env = check_profile(exe, base)
        launch(exe, base, env)
        capture_all_tasks(exe, base, env)
        run('codesign', '--verify', '--deep', '--strict', bundle)
        run('hdiutil', 'create', '-volname', APP, '-srcfolder', stage, '-ov', '-format', 'UDZO', dist / name)
        run('hdiutil', 'verify', dist / name, stdout=sp.DEVNULL)
        mount = base / 'mounted'
        run('hdiutil', 'attach', '-readonly', '-nobrowse', '-mountpoint', mount, dist / name)
        try:
            copied = mount / bundle.name
            run('codesign', '--verify', '--deep', '--strict', '--verbose=2', copied)
            run(copied / 'Contents/MacOS/fern', '--check-preview', env=env, timeout=60)
        finally:
            run('hdiutil', 'detach', mount)
        digest = hashlib.sha256((dist / name).read_bytes()).hexdigest()
        print(f'DMG SHA256 {digest}  {name}')
        (dist / 'SHA256.txt').write_text(f'{digest}  {name}\n')
        with open(os.environ['GITHUB_STEP_SUMMARY'], 'a') as summary:
            summary.write(f'### Fern Tabs Preview 4 · Apple Silicon\n\n{version} · arm64 · ad hoc · offline sample profile\n\n')
            summary.write(f'Verified DMG SHA-256: {digest}\n\n')


if __name__ == '__main__':
    if sys.argv[1:] == ['prepare']:
        prepare()
    elif sys.argv[1:] == ['package', TARGET]:
        package(TARGET)
    else:
        raise SystemExit('expected prepare or package aarch64-apple-darwin')
