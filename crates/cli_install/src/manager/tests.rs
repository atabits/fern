use super::*;
use crate::receipt::profile_at;
use tempfile::TempDir;

fn fixture(dir: &TempDir) -> Result<Manager> {
    let root = dir.path();
    let bin = root.join("Test User/.local/bin");
    let profile = root.join("Данные/Data");
    fs::create_dir_all(&profile)?;
    fs::write(profile.join("tasks.db"), b"keep")?;
    fs::write(root.join("Данные/.portable"), b"")?;
    let origin = root.join("Fern.exe");
    fs::write(&origin, b"gui")?;
    Ok(Manager {
        paths: Paths {
            bin: bin.join(if cfg!(windows) {
                "fern-cli.exe"
            } else {
                "fern-cli"
            }),
            receipt: root.join("private/installation.json"),
        },
        profile,
        origin,
        source: Source::Embedded(b"build one"),
        portable: true,
        version: "1.0.0",
        search: vec![bin],
        user_path: None,
    })
}

#[test]
fn no_install_without_consent_then_automatic_copy_update_and_remove() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut m = fixture(&dir)?;
    assert_eq!(m.perform(Action::Inspect)?.status, Status::Available);
    m.perform(Action::Startup)?;
    assert!(!m.paths.bin.parent().unwrap().exists());
    assert!(!m.paths.receipt.parent().unwrap().exists());
    let first = m.perform(Action::Install)?;
    assert_eq!(
        first.status,
        Status::Installed {
            version: "1.0.0".into(),
            on_path: true
        }
    );
    assert_eq!(m.perform(Action::Install)?, first);
    assert_eq!(fs::read(&m.paths.bin)?, b"build one");
    assert_eq!(
        profile_at(&m.paths, &m.paths.bin)?.as_ref(),
        Some(&m.profile)
    );
    assert!(profile_at(&m.paths, &m.origin)?.is_none());
    m.source = Source::Embedded(b"build two");
    m.version = "1.0.1";
    assert!(matches!(
        m.perform(Action::Inspect)?.status,
        Status::Update { .. }
    ));
    let updated = m.perform(Action::Startup)?;
    assert_eq!(
        updated.status,
        Status::Installed {
            version: "1.0.1".into(),
            on_path: true
        }
    );
    assert_eq!(fs::read(&m.paths.bin)?, b"build two");
    m.source = Source::Embedded(b"same version, rebuilt");
    m.perform(Action::Startup)?;
    assert_eq!(fs::read(&m.paths.bin)?, b"same version, rebuilt");
    let neighbor = m.paths.bin.with_file_name("other");
    fs::write(&neighbor, b"keep")?;
    assert_eq!(m.perform(Action::Remove)?.status, Status::Available);
    m.perform(Action::Startup)?;
    assert!(!m.paths.bin.exists() && !m.paths.receipt.exists());
    assert_eq!(fs::read(neighbor)?, b"keep");
    assert_eq!(fs::read(m.profile.join("tasks.db"))?, b"keep");
    Ok(())
}

#[test]
fn manual_deletion_or_moved_app_requires_explicit_repair() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut m = fixture(&dir)?;
    m.search.clear();
    assert!(matches!(
        m.perform(Action::Install)?.status,
        Status::Installed { on_path: false, .. }
    ));
    m.origin = dir.path().join("moved.exe");
    m.source = Source::Embedded(b"other build");
    assert_eq!(m.perform(Action::Startup)?.status, Status::Repair);
    assert_eq!(fs::read(&m.paths.bin)?, b"build one");
    fs::remove_file(&m.paths.bin)?;
    m.perform(Action::Startup)?;
    assert!(!m.paths.bin.exists());
    m.perform(Action::Install)?;
    assert_eq!(fs::read(&m.paths.bin)?, b"other build");
    Ok(())
}

#[test]
fn existing_or_substituted_commands_are_never_claimed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut m = fixture(&dir)?;
    let other = dir.path().join(m.paths.bin.file_name().unwrap());
    fs::write(&other, b"independent CLI")?;
    m.search.push(dir.path().into());
    let conflict = m.perform(Action::Install)?;
    assert_eq!(conflict.status, Status::Conflict);
    assert_eq!(conflict.path.as_ref(), Some(&other));
    assert!(!m.paths.receipt.exists());
    m.search.pop();
    fs::create_dir_all(m.paths.bin.parent().unwrap())?;
    fs::write(&m.paths.bin, b"build one")?;
    assert_eq!(m.perform(Action::Install)?.status, Status::Conflict);
    assert!(!m.paths.receipt.exists());
    fs::remove_file(&m.paths.bin)?;
    m.perform(Action::Install)?;
    fs::write(&m.paths.bin, b"replacement")?;
    assert!(profile_at(&m.paths, &m.paths.bin)?.is_none());
    m.source = Source::Embedded(b"new CLI");
    for action in [
        Action::Inspect,
        Action::Startup,
        Action::Install,
        Action::Remove,
    ] {
        let status = m.perform(action)?;
        assert_eq!(status.status, Status::Conflict);
        assert!(!status.can_remove);
        assert_eq!(fs::read(&m.paths.bin)?, b"replacement");
    }
    assert_eq!(fs::read(other)?, b"independent CLI");
    Ok(())
}

#[test]
fn a_new_path_conflict_does_not_redirect_or_disable_a_managed_update() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut m = fixture(&dir)?;
    m.perform(Action::Install)?;
    let other = dir.path().join(m.paths.bin.file_name().unwrap());
    fs::write(&other, b"independent CLI")?;
    m.search.insert(0, dir.path().into());
    assert_eq!(m.perform(Action::Inspect)?.status, Status::Conflict);
    m.source = Source::Embedded(b"new CLI");
    m.perform(Action::Startup)?;
    assert_eq!(fs::read(&m.paths.bin)?, b"new CLI");
    assert_eq!(fs::read(&other)?, b"independent CLI");
    m.perform(Action::Remove)?;
    assert!(!m.paths.bin.exists());
    assert_eq!(fs::read(other)?, b"independent CLI");
    Ok(())
}

#[test]
fn interrupted_update_recovers_on_either_side_of_atomic_rename() -> Result<()> {
    for deployed in [false, true] {
        let dir = tempfile::tempdir()?;
        let mut m = fixture(&dir)?;
        m.perform(Action::Install)?;
        m.source = Source::Embedded(b"new bytes");
        m.version = "1.1.0";
        let mut record = m.paths.read()?.unwrap();
        record.pending = Some(m.source.payload()?);
        m.write(&record, false)?;
        if deployed {
            m.deploy(Some(&record.payload))?;
        }
        m.perform(Action::Startup)?;
        assert_eq!(fs::read(&m.paths.bin)?, b"new bytes");
        let done = m.paths.read()?.unwrap();
        assert_eq!(done.version, "1.1.0");
        assert!(done.pending.is_none());
        assert_eq!(done.payload, m.source.payload()?);
    }
    Ok(())
}

#[test]
fn disconnected_portable_profile_and_other_profiles_never_silently_redirect() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut m = fixture(&dir)?;
    m.perform(Action::Install)?;
    let original = m.profile.clone();
    m.profile = dir.path().join("another");
    fs::create_dir_all(&m.profile)?;
    fs::write(m.profile.join("tasks.db"), b"another")?;
    m.portable = false;
    m.source = Source::Embedded(b"upgrade");
    assert_eq!(m.perform(Action::Inspect)?.status, Status::Repair);
    assert_eq!(m.perform(Action::Startup)?.status, Status::Repair);
    assert_eq!(profile_at(&m.paths, &m.paths.bin)?, Some(original.clone()));
    fs::remove_file(original.parent().unwrap().join(".portable"))?;
    assert!(profile_at(&m.paths, &m.paths.bin).is_err());
    m.perform(Action::Install)?;
    assert_eq!(profile_at(&m.paths, &m.paths.bin)?, Some(m.profile.clone()));
    fs::remove_file(m.profile.join("tasks.db"))?;
    assert!(profile_at(&m.paths, &m.paths.bin).is_err());
    Ok(())
}

#[test]
fn path_registration_requires_a_click_and_respects_existing_entries() -> Result<()> {
    for added in [true, false] {
        let dir = tempfile::tempdir()?;
        let mut m = fixture(&dir)?;
        m.user_path = Some(UserPath {
            add: if added { |_| Ok(true) } else { |_| Ok(false) },
            contains: |_| Ok(true),
            remove: if added {
                |_| Ok(())
            } else {
                |_| panic!("pre-existing PATH entry")
            },
        });
        m.perform(Action::Startup)?;
        m.perform(Action::Install)?;
        assert_eq!(m.paths.read()?.unwrap().path_added, added);
        m.user_path.as_mut().unwrap().add = |_| panic!("unexpected PATH edit");
        m.source = Source::Embedded(b"update");
        m.perform(Action::Startup)?;
        m.perform(Action::Remove)?;
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn disk_image_and_translocation_are_distinct_from_a_portable_mac_app() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let app = dir.path().join("Fern.app/Contents/MacOS/fern");
    assert!(!transient_mac_location(&app));
    std::os::unix::fs::symlink("/Applications", dir.path().join("Applications"))?;
    assert!(transient_mac_location(&app));
    assert!(transient_mac_location(Path::new(
        "/private/var/folders/123/AppTranslocation/XYZ/d/Fern.app/Contents/MacOS/fern"
    )));
    Ok(())
}

#[cfg(unix)]
#[test]
fn link_follows_replacement_but_never_overwrites_a_retargeted_or_dangling_link() -> Result<()> {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let dir = tempfile::tempdir()?;
    let mut m = fixture(&dir)?;
    let helper = dir.path().join("bundle/fern-cli");
    fs::create_dir_all(helper.parent().unwrap())?;
    fs::write(&helper, b"v1")?;
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o755))?;
    m.source = Source::Link(helper.clone());
    fs::create_dir_all(m.paths.bin.parent().unwrap())?;
    symlink("does-not-exist", &m.paths.bin)?;
    assert_eq!(m.perform(Action::Install)?.status, Status::Conflict);
    fs::remove_file(&m.paths.bin)?;
    m.perform(Action::Install)?;
    fs::write(&helper, b"v2")?;
    assert_eq!(fs::read(&m.paths.bin)?, b"v2");
    let moved = dir.path().join("moved/fern-cli");
    fs::create_dir_all(moved.parent().unwrap())?;
    fs::rename(&helper, &moved)?;
    m.origin = moved.with_file_name("fern");
    m.source = Source::Link(moved.clone());
    assert_eq!(m.perform(Action::Startup)?.status, Status::Repair);
    m.perform(Action::Install)?;
    assert_eq!(fs::read_link(&m.paths.bin)?, moved);
    fs::remove_file(&m.paths.bin)?;
    symlink(&helper, &m.paths.bin)?;
    assert_eq!(m.perform(Action::Remove)?.status, Status::Conflict);
    assert_eq!(fs::read_link(&m.paths.bin)?, helper);
    Ok(())
}
