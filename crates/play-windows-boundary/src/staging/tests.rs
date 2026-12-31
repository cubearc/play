use super::*;
use std::cell::RefCell;

const ID: &str = "44eb44c8e4034543894df64c8045fe44";

#[test]
fn restart_reclaims_only_registered_artifacts_and_retries_busy_profiles() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let owned = root.path().join(ID);
    let image = owned.join("image");
    fs::create_dir_all(&image)?;
    fs::write(owned.join("owner"), b"CubeArc.Play.v1")?;
    fs::write(owned.join("1.pending"), b"")?;
    fs::write(owned.join("32.pending"), b"")?;
    fs::write(image.join("play-helper.exe"), b"artifact")?;
    let called = RefCell::new(Vec::new());
    recover(root.path(), |name| {
        called.borrow_mut().push(name.to_owned());
        if name.ends_with(".32") {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    })?;
    assert_eq!(
        *called.borrow(),
        [
            format!("CubeArc.Play.{ID}.1"),
            format!("CubeArc.Play.{ID}.32")
        ]
    );
    assert!(!image.exists());
    assert!(!owned.join("1.pending").exists());
    assert!(owned.join("32.pending").exists());
    recover(root.path(), |name| {
        assert_eq!(name, format!("CubeArc.Play.{ID}.32"));
        Ok(())
    })?;
    assert!(!owned.exists());
    recover(root.path(), |_| panic!("duplicate cleanup"))
}

#[test]
fn active_leases_survive_other_engines_and_unknown_files_are_preserved() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let lease = Lease::create(root.path())?;
    assert!(lease.reserve(0).is_err());
    assert!(lease.reserve(33).is_err());
    let ticket = lease.reserve(1)?;
    assert!(lease.reserve(1).is_err());
    let image = lease.image();
    fs::create_dir(&image)?;
    let foreign = image.join("user-data");
    fs::write(&foreign, b"unchanged")?;
    recover(root.path(), |_| panic!("live lease"))?;
    assert!(ticket.marker.is_file());
    drop(lease);
    recover(root.path(), |name| {
        assert_eq!(name, ticket.name);
        Ok(())
    })?;
    assert_eq!(fs::read(&foreign)?, b"unchanged");
    assert!(!ticket.marker.exists());
    Ok(())
}

#[test]
fn skip_unmarked_or_unrecognized_directories() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    for (id, owner) in [(ID, "CubeArc.Play.v10"), ("unknown", "CubeArc.Play.v1")] {
        let dir = root.path().join(id);
        fs::create_dir(&dir)?;
        fs::write(dir.join("owner"), owner)?;
        fs::write(dir.join("1.pending"), b"")?;
        recover(root.path(), |_| panic!("unrecognized owner"))?;
        assert!(dir.join("1.pending").exists());
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn never_follow_redirects() -> io::Result<()> {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir()?;
    let outside = tempfile::tempdir()?;
    let target = outside.path().join("play-helper.exe");
    fs::write(&target, b"not ours")?;
    let lease = Lease::create(root.path())?;
    symlink(outside.path(), lease.image())?;
    symlink(lease.dir.join("owner"), lease.ticket(1).marker)?;
    drop(lease);
    recover(root.path(), |_| panic!("indirect marker"))?;
    assert!(target.exists());
    Ok(())
}

#[cfg(windows)]
#[test]
fn owner_exit_without_destructors_reclaims_real_windows_profile_and_executable() -> io::Result<()> {
    use crate::profile::{self, Profile};
    use std::{env, process};
    const ROOT: &str = "PLAY_BOUNDARY_TEST_STAGING";
    if let Some(root) = env::var_os(ROOT) {
        let lease = Lease::create(Path::new(&root))?;
        fs::create_dir(lease.image())?;
        fs::copy(env::current_exe()?, lease.image().join("play-helper.exe"))?;
        let _profile = Profile::new(lease.reserve(1)?)?;
        process::exit(0);
    }
    let root = tempfile::tempdir()?;
    let status = process::Command::new(env::current_exe()?)
        .arg("--exact")
        .arg("staging::tests::owner_exit_without_destructors_reclaims_real_windows_profile_and_executable")
        .env(ROOT, root.path())
        .status()?;
    assert!(status.success());
    let abandoned = fs::read_dir(root.path())?
        .next()
        .expect("staged image")?
        .path();
    let lease = Lease::claim(abandoned.clone())?;
    assert!(lease.image().join("play-helper.exe").is_file());
    let ticket = lease.ticket(1);
    assert!(ticket.marker.exists());
    assert!(Profile::allocate(&ticket.name).is_err());
    drop(lease);
    recover(root.path(), profile::delete)?;
    assert!(!abandoned.exists());
    // Re-creating the identical profile proves the OS entry itself is gone.
    drop(Profile::new(ticket)?);
    Ok(())
}
