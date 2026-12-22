#!/usr/bin/env python3
"""Private, application-complete Apple Silicon test. Do not invoke a release workflow."""
import base64
import hashlib
import json
import os
from pathlib import Path
import plistlib
import secrets
import shutil
import sqlite3
import subprocess as sp
import sys
import tempfile
import time

APP = "Fern Tabs Test"
ID = "io.github.atabits.fern.tabs-test"
ARCH = "aarch64-apple-darwin"
HEAD = "9267bfea68f3338cdbae841fddb0a2f6dfda7838"
ROOT = Path(__file__).resolve().parents[1]
PROFILE = Path.home() / "Library/Application Support" / APP
RECIPIENT = b"""-----BEGIN PUBLIC KEY-----
MIIBojANBgkqhkiG9w0BAQEFAAOCAY8AMIIBigKCAYEA37UR+eoQ+TVgihkHFuzh
zKuYpl0zdd2h1CzZbv5RUeuXlnJ+d/oWZylD6kg8Pofji0fW44EQhrTcVpGweifP
5iBDw69VA2FTPGmQ1vnLX5dtOEzlpYtriCggMvXbWBdKGbE9f4eS8qme3enFg51f
Rgfw1elebM/inIOm5Vm586mZuRpnagSEyNzZv+7MOj2x0Fz3GRGLDAbaYdnKcz9n
5UgYZIP+mDY58BjV6jfY/4sCGUnEdrDwPw0yV3a2H6eJLmaAP8CAD7w+NvUSxUs4
VsRXr7Sa0JHeTqWmP25DGo5vMkTn52ku55KFZu41+2r/jseC8Dr5glJkK06XFkqU
3frATLNR5kZ8NrNoeh0U1KIeMweOf63rcregeDgx+rI5TojKlAchFSLVvPTHekUK
tW+5Ib8D0f1djXrh0UfLOC8HLUNF/cPh+C2CqgoBEgh02KI5Wd/4SbFq08Lkjy9N
bDCHz8ITC2L/qaGncLxTzu4iZO6QMUyrdAmZdL9YYF57AgMBAAE=
-----END PUBLIC KEY-----
"""


def run(*args, **kwargs):
    return sp.run([str(a) for a in args], check=True, timeout=kwargs.pop("timeout", 100), **kwargs)


def read(*args):
    return run(*args, capture_output=True).stdout.decode().strip()


def once(source, old, new):
    if source.count(old) != 1:
        raise ValueError(f"Unexpected template at {old[:60]}")
    return source.replace(old, new)


def edits():
    # The public profile, its credential service, update channel and CLI installation
    # must never be selected by this test bundle. Keep the normal startup path,
    # settings, plugins, tray, backups, reminders, account UI and synchronization.
    return {
        "crates/desktop_common/src/paths.rs": [
            ('''    if let Some(dir) = &crate::runtime_config::RuntimeConfig::get().data_dir_override {
        return Ok(dir.clone());
    }
    if let Some(dir) = portable::data_dir() {
        return Ok(dir.to_owned());
    }
    Ok(dirs::data_dir().context("cannot determine the user data directory")?.join("fern-tasks"))''',
             '    Ok(dirs::data_dir().context("cannot determine the user data directory")?.join("' + APP + '"))'),
            ('''    if let Some(dir) = portable::data_dir() {
        let cache = dir.join("cache");''',
             '''    if let Ok(dir) = data_dir() {
        let cache = dir.join("cache");'''),
            ('use crate::portable;', ''),
            ('pub const DEFAULT_APP_ID: &str = "fern-tasks";', 'pub const DEFAULT_APP_ID: &str = "fern-tabs-test";'),
            ('dirs::cache_dir().map(|d| d.join("fern-tasks"))', 'dirs::cache_dir().map(|d| d.join("' + APP + '"))'),
        ],
        "crates/desktop_common/src/cloud_vault.rs": [
            ('"https://fern.atabits.com/cloud-vault-v1"', '"https://tabs-test.fern.invalid/cloud-vault-v1"'),
            ('"fern-cloud-vault"', '"fern-tabs-test-cloud-vault"'),
        ],
        "apps/desktop/src/cli_install.rs": [
            ('if desktop_common::is_dev_state() {', 'if cfg!(target_os = "macos") || desktop_common::is_dev_state() {'),
        ],
        "apps/desktop/src/updater.rs": [
            ('if cfg!(debug_assertions) || desktop_common::is_dev_state() {',
             'if cfg!(target_os = "macos") || cfg!(debug_assertions) || desktop_common::is_dev_state() {'),
        ],
        "apps/desktop/src/reminders/platform/macos.rs": [
            ('notify_rust::set_application("io.github.atabits.fern")', 'notify_rust::set_application("' + ID + '")'),
            ('notification.appname("Fern")', 'notification.appname("' + APP + '")'),
        ],
        "apps/desktop/src/main.rs": [
            ('app_id: Some(desktop_common::app_id()),', 'app_id: Some("' + ID + '".into()),'),
            ('                touch::init(window, cx);',
             '                touch::init(window, cx);\n                window.set_window_title("' + APP + '");'),
        ],
        "apps/cli/src/fern_cli.rs": [
            ('        .join("fern-tasks"))', '        .join("' + APP + '"))'),
            ('''    let env_dir = std::env::var_os("FERN_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);''',
             '''    let env_dir = Some(dirs::data_dir()
        .context("cannot determine the user data directory")?.join("Fern Tabs Test"));'''),
            ('    FERN_DATA_DIR        Directory containing tasks.db (defaults to standard Fern data dir)',
             '    This test CLI uses the isolated Fern Tabs Test directory unless --data-dir is explicit.'),
        ],
    }


def prepare():
    assert read("git", "rev-parse", "HEAD") == HEAD
    assert not read("git", "status", "--porcelain")
    for path, replacements in edits().items():
        body = Path(path).read_text()
        for old, new in replacements:
            body = once(body, old, new)
        Path(path).write_text(body)
    assert set(read("git", "diff", "--name-only").splitlines()) == set(edits())
    assert "self.open_settings_at(notes, None, window, cx);" in Path("apps/desktop/src/app_view.rs").read_text()
    assert "this.start_sync(cx);" in Path("apps/desktop/src/app_view.rs").read_text()
    assert "init_plugin_host(safe_mode, plugin_db_path, locale.code(), cx);" in Path("apps/desktop/src/main.rs").read_text()
    assert "TabBarMode" in Path("crates/core/src/preferences.rs").read_text()
    print("Using", HEAD, "with a separate profile, independent Keychain service and updater isolation", flush=True)


def make_info(version, number):
    template = Path("script/package").read_text().split('<?xml version=', 1)[1].split("</plist>", 1)[0]
    info = plistlib.loads(('<?xml version=' + template + '</plist>').replace('$version', version).encode())
    info.update(CFBundleDisplayName=APP, CFBundleName=APP, CFBundleIdentifier=ID,
                CFBundleVersion=number, CFBundleShortVersionString=version,
                FernTestSource=HEAD, NSHighResolutionCapable=True)
    # Never register the stable application's fern:// handler.
    info.pop("CFBundleURLTypes", None)
    return info


def assemble(base, number):
    binary = Path("target") / ARCH / "release"
    stage = base / "volume"
    app = stage / (APP + ".app")
    mac = app / "Contents/MacOS"
    resources = app / "Contents/Resources"
    mac.mkdir(parents=True)
    resources.mkdir()
    for tool in ["fern", "fern-cli"]:
        exe = mac / tool
        shutil.copy2(binary / tool, exe)
        assert read("lipo", "-archs", exe) == "arm64"
    version = read(mac / "fern", "--version").split()[1]
    assert read(mac / "fern-cli", "--version") == "fern-cli " + version
    meta = app / "Contents/Info.plist"
    meta.write_bytes(plistlib.dumps(make_info(version, number)))
    run("plutil", "-lint", meta)
    iconset = base / "AppIcon.iconset"
    iconset.mkdir()
    for size in [16, 32, 128, 256, 512]:
        for scale, suffix in [(1, ""), (2, "@2x")]:
            run("sips", "-z", size * scale, size * scale, "assets/icon/icon-macos-1024.png",
                "--out", iconset / f"icon_{size}x{size}{suffix}.png", stdout=sp.DEVNULL)
    run("iconutil", "-c", "icns", iconset, "-o", resources / "AppIcon.icns")
    run("codesign", "--force", "--sign", "-", mac / "fern-cli")
    run("codesign", "--force", "--sign", "-", app)
    run("codesign", "--verify", "--deep", "--strict", "--verbose=2", app)
    (stage / "Applications").symlink_to("/Applications", target_is_directory=True)
    print("Verified optimized arm64 desktop and CLI", version, "in an isolated ad-hoc signed app", flush=True)
    return stage, version


def window_probe(base):
    source = base / "WindowProbe.swift"
    source.write_text('''import AppKit
import CoreGraphics
import Foundation

let bid = CommandLine.arguments[1]
let mode = CommandLine.arguments[2]
if mode == "stop" {
    for app in NSRunningApplication.runningApplications(withBundleIdentifier: bid) {
        _ = app.terminate()
    }
    exit(0)
}
let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
for row in windows {
    guard let pid = row[kCGWindowOwnerPID as String] as? Int,
          (row[kCGWindowLayer as String] as? Int) == 0,
          let app = NSRunningApplication(processIdentifier: pid_t(pid)),
          app.bundleIdentifier == bid,
          let bounds = row[kCGWindowBounds as String] as? [String: Any],
          let width = bounds["Width"] as? Double, let height = bounds["Height"] as? Double,
          width >= 400 && height >= 250 else { continue }
    print(pid, Int(width), Int(height))
    break
}
''')
    tool = base / "check-window"
    run("xcrun", "swiftc", source, "-o", tool, timeout=180)
    return tool


def launch(app, probe, base, env, finder):
    out = base / "launch.log"
    command = ["open", "-n", "-W", str(app)] if finder else [str(app / "Contents/MacOS/fern")]
    with out.open("w") as stream:
        process = sp.Popen(command, env=env, stdout=stream, stderr=sp.STDOUT)
        try:
            window = ""
            for _ in range(55):
                time.sleep(1)
                if process.poll() is not None:
                    break
                window = read(probe, ID, "window")
                if window:
                    break
            if not window:
                print(out.read_text(errors="replace")[-2000:])
                raise RuntimeError("No test window visible on the Apple Silicon runner")
            pid, w, h = map(int, window.split())
            if not finder:
                assert process.pid == pid
            time.sleep(2)
            assert process.poll() is None and (PROFILE / "tasks.db").is_file()
            print("Verified", "Launch Services" if finder else "first startup", "on macOS", w, "x", h, flush=True)
        finally:
            run(probe, ID, "stop")
            try:
                process.wait(timeout=14)
            except sp.TimeoutExpired:
                process.terminate()
                process.wait(timeout=10)
            assert not read(probe, ID, "window"), "test window still open"


def smoke(app, version, base):
    # Execute the deliverable, not the compiler output. This checkout lives
    # on a fresh hosted worker. Do not import a profile or contact a user account.
    run("codesign", "--verify", "--deep", "--strict", "--verbose=2", app)
    info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    assert info["CFBundleIdentifier"] == ID and "CFBundleURLTypes" not in info
    gui = app / "Contents/MacOS/fern"
    cli = app / "Contents/MacOS/fern-cli"
    assert read(gui, "--version") == "fern " + version
    assert read(cli, "--version") == "fern-cli " + version
    assert "fern-cli" in read(cli, "--help")
    assert "Usage" in read(gui, "--help") or "USAGE" in read(gui, "--help")
    default = PROFILE.parent / "fern-tasks" / "tasks.db"
    assert not default.exists() and not PROFILE.exists()
    foreign = base / "must-not-use"
    env = {**os.environ, "FERN_DATA_DIR": str(foreign)}
    probe = window_probe(base)
    launch(app, probe, base, env, False)
    assert not foreign.exists() and not default.exists()
    title = "Local test " + secrets.token_hex(6)
    added = run(cli, "--json", "add", "--no-parse", title, env=env, capture_output=True).stdout
    assert title in added.decode()
    assert title in read(cli, "--json", "list")
    launch(app, probe, base, os.environ.copy(), True)
    assert title in read(cli, "--json", "list")
    assert not foreign.exists() and not default.exists()
    with sqlite3.connect((PROFILE / "tasks.db").as_uri() + "?mode=ro", uri=True) as db:
        assert db.execute("PRAGMA quick_check").fetchone() == ("ok",)
        assert db.execute("SELECT COUNT(*) FROM tasks WHERE title=?", (title,)).fetchone()[0] == 1
        assert db.execute("SELECT COUNT(*) FROM settings WHERE key='demo_start_project'").fetchone()[0] == 0
        assert db.execute("SELECT value FROM settings WHERE key='appearance.project_tabs'").fetchone() in (None, ("auto",))
    print("Verified profile separation, normal setup, CLI write, cold start, default tab mode and database integrity", flush=True)


def seal(base, password):
    key = base / "delivery-public.pem"
    key.write_bytes(RECIPIENT)
    candidates = [Path("/opt/homebrew/opt/openssl@3/bin/openssl"),
                  Path("/usr/local/opt/openssl@3/bin/openssl")]
    openssl = next((str(path) for path in candidates if path.is_file()), "openssl")
    sealed = run(openssl, "pkeyutl", "-encrypt", "-pubin", "-inkey", key, "-pkeyopt",
                 "rsa_padding_mode:oaep", "-pkeyopt", "rsa_oaep_md:sha256", "-pkeyopt",
                 "rsa_mgf1_md:sha256", input=password, capture_output=True).stdout
    assert len(sealed) == 384
    return base64.b64encode(sealed).decode("ascii")


def package():
    assert read("git", "rev-parse", "HEAD") == HEAD
    assert read("uname", "-m") == "arm64"
    number = os.environ["GITHUB_RUN_NUMBER"]
    assert number.isdigit()
    output = ROOT / "dist/protected-87"
    assert not output.exists()
    with tempfile.TemporaryDirectory() as private:
        base = Path(private)
        stage, version = assemble(base, number)
        name = f"Fern-Tabs-Test-{number}-macOS-arm64.dmg"
        image = base / name
        password = secrets.token_urlsafe(18).encode("ascii")
        envelope = seal(base, password)
        # Never store a cleartext password or unprotected installer in the
        # artifact directory, command line, environment, step summary or log.
        for attempt in range(3):
            try:
                run("hdiutil", "create", "-volname", APP, "-srcfolder", stage,
                    "-ov", "-fs", "HFS+", "-format", "UDZO", "-encryption", "AES-256", "-stdinpass",
                    image, input=password + b"\0", timeout=200)
                break
            except sp.CalledProcessError:
                if attempt == 2:
                    raise
                time.sleep(4)
        with image.open("rb") as content:
            assert content.read(8) == b"encrcdsa", "refuse an unprotected disk image"
        run("hdiutil", "verify", "-stdinpass", image, input=password + b"\0", stdout=sp.DEVNULL, timeout=180)
        mount = base / "mounted"
        run("hdiutil", "attach", "-readonly", "-nobrowse", "-stdinpass", "-mountpoint",
            mount, image, input=password + b"\0", timeout=100)
        try:
            assert (mount / "Applications").readlink() == Path("/Applications")
            smoke(mount / (APP + ".app"), version, base)
        finally:
            run("hdiutil", "detach", mount, timeout=100)
        digest = hashlib.sha256(image.read_bytes()).hexdigest()
        output.mkdir(parents=True)
        shutil.move(str(image), output / name)
        print("Verified protected DMG SHA256", digest, name, flush=True)
        print("SEALED_DMG_ACCESS", envelope, flush=True)


if __name__ == "__main__":
    os.chdir(ROOT / "product")
    if sys.argv[1:] == ["prepare"]:
        prepare()
    elif sys.argv[1:] == ["package"]:
        package()
    else:
        raise SystemExit("expected prepare or package")
