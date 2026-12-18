//! Exercise the real packaged bytes, opt-in and upgrade in a clean login shell.
//! The child has a private HOME and never inherits the developer's data directory.
#![cfg(target_os = "linux")]

use std::fs;
use std::process::Command;

use anyhow::Result;
use fern_cli_install::{Action, Bundle, Status, manage};

#[test]
fn desktop_installs_and_refreshes_cli_in_an_isolated_home() -> Result<()> {
    if let Some(root) = std::env::var_os("FERN_CLI_TEST_CHILD") {
        let root = std::path::PathBuf::from(root);
        assert_eq!(dirs::home_dir().as_deref(), Some(root.as_path()));
        assert!(root.join(".fern-test-home").is_file());
        return exercise();
    }
    let dir = tempfile::tempdir()?;
    let home = dir.path().join("Fern Test");
    fs::create_dir(&home)?;
    fs::write(home.join(".fern-test-home"), b"")?;
    let output = Command::new(std::env::current_exe()?)
        .env_clear()
        .env("HOME", &home)
        .env(
            "PATH",
            format!("{}/.local/bin:/usr/bin:/bin", home.display()),
        )
        .env("FERN_CLI_TEST_CHILD", &home)
        .args([
            "--exact",
            "desktop_installs_and_refreshes_cli_in_an_isolated_home",
            "--nocapture",
        ])
        .output()?;
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!home.join(".bashrc").exists() && !home.join(".profile").exists());
    Ok(())
}

fn exercise() -> Result<()> {
    let home = dirs::home_dir().unwrap();
    let profile = home.join("USB Drive/Data");
    fs::create_dir_all(&profile)?;
    let usb = profile.parent().unwrap();
    fs::write(usb.join(".portable"), b"")?;
    let actual = env!("CARGO_BIN_EXE_fern-cli");
    let seed = Command::new(actual)
        .env("FERN_DATA_DIR", &profile)
        .args(["add", "--no-parse", "Portable task", "--json"])
        .output()?;
    assert!(seed.status.success());
    let gui = usb.join("Fern.AppImage");
    fs::write(&gui, b"test")?;
    let bundle = |payload| Bundle {
        executable: home.join(".mount_fern/usr/bin/fern"),
        app_image: Some(gui.clone()),
        embedded: Some(payload),
        profile: profile.clone(),
        portable: true,
        flatpak: false,
    };
    let run = |cmd: &str| Command::new("/bin/sh").args(["-c", cmd]).output();
    // During clippy and cargo check the binary path is a placeholder.
    static CLI: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
        fs::read(env!("CARGO_BIN_EXE_fern-cli")).expect("read the CLI built by Cargo")
    });
    let bytes = CLI.as_slice();
    manage(bundle(bytes), Action::Startup)?;
    assert!(!home.join(".local/bin").exists());
    assert!(!run("command -v fern-cli")?.status.success());
    let old = manage(bundle(b"old build"), Action::Install)?;
    assert!(matches!(old.status, Status::Installed { .. }));
    let bin = old.path.unwrap();
    assert_eq!(fs::read(&bin)?, b"old build");
    manage(bundle(bytes), Action::Startup)?;
    assert!(run("fern-cli --help")?.status.success());
    let listed = run("fern-cli list --json")?;
    assert!(listed.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&listed.stdout)?[0]["title"],
        "Portable task"
    );
    assert!(
        run("fern-cli add --no-parse 'From terminal' --json")?
            .status
            .success()
    );
    let result = Command::new(actual)
        .env("FERN_DATA_DIR", &profile)
        .args(["list", "--json"])
        .output()?;
    assert!(String::from_utf8_lossy(&result.stdout).contains("From terminal"));
    fs::rename(usb, home.join("removed"))?;
    assert!(!run("fern-cli list --json")?.status.success());
    assert!(run("fern-cli --version")?.status.success());
    assert_eq!(
        run("FERN_DATA_DIR=$HOME/other fern-cli list --json")?.stdout,
        b"[]\n"
    );
    assert_eq!(
        run("fern-cli --data-dir \"$HOME/other\" list --json")?.stdout,
        b"[]\n"
    );
    assert!(!home.join(".local/share/fern-tasks/tasks.db").exists());
    fs::rename(home.join("removed"), usb)?;
    manage(bundle(bytes), Action::Remove)?;
    manage(bundle(bytes), Action::Startup)?;
    assert!(!bin.exists());
    assert!(profile.join("tasks.db").is_file());
    Ok(())
}
