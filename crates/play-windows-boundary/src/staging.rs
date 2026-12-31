//! Only the trusted engine owns this journal. Never accept profile names or
//! deletion paths from disk, or sweep the shared temporary directory.
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

const OWNER: &[u8] = b"CubeArc.Play.v1";
pub(super) const SLOTS: usize = 32;

fn plain(path: &Path) -> io::Result<fs::Metadata> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other("unexpected staging reparse point"));
        }
    }
    if meta.is_dir() || meta.is_file() {
        Ok(meta)
    } else {
        Err(io::Error::other("unexpected staging entry"))
    }
}

pub(super) struct Lease {
    dir: PathBuf,
    id: String,
    owner: Option<File>,
}

pub(super) struct Ticket {
    pub name: String,
    marker: PathBuf,
}

impl Ticket {
    pub fn release(&self, delete: impl Fn(&str) -> io::Result<()>) -> io::Result<()> {
        delete(&self.name)?;
        fs::remove_file(&self.marker)
    }
}

impl Lease {
    pub fn create(root: &Path) -> io::Result<Self> {
        if let Err(err) = fs::create_dir(root)
            && err.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(err);
        }
        plain(root)?;
        let id = Uuid::new_v4().simple().to_string();
        let dir = root.join(&id);
        fs::create_dir(&dir)?;
        let mut owner = File::create_new(dir.join("owner"))?;
        owner.try_lock()?;
        owner.write_all(OWNER)?;
        owner.sync_all()?;
        Ok(Self {
            dir,
            id,
            owner: Some(owner),
        })
    }

    fn claim(dir: PathBuf) -> io::Result<Self> {
        let id = dir.file_name().and_then(|s| s.to_str()).unwrap_or_default();
        if id.len() != 32 || !id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(io::Error::other("unknown image id"));
        }
        plain(&dir)?;
        let path = dir.join("owner");
        if !plain(&path)?.is_file() {
            return Err(io::Error::other("invalid owner"));
        }
        let mut owner = File::options().read(true).write(true).open(path)?;
        owner.try_lock()?;
        let mut bytes = [0; OWNER.len()];
        owner.read_exact(&mut bytes)?;
        if bytes != OWNER || owner.metadata()?.len() != OWNER.len() as u64 {
            return Err(io::Error::other("unknown staging owner"));
        }
        Ok(Self {
            id: id.to_owned(),
            dir,
            owner: Some(owner),
        })
    }

    pub fn image(&self) -> PathBuf {
        self.dir.join("image")
    }

    fn ticket(&self, slot: usize) -> Ticket {
        Ticket {
            name: format!("CubeArc.Play.{}.{slot}", self.id),
            marker: self.dir.join(format!("{slot}.pending")),
        }
    }

    pub fn reserve(&self, slot: usize) -> io::Result<Ticket> {
        if !(1..=SLOTS).contains(&slot) {
            return Err(io::Error::other("invalid profile slot"));
        }
        let ticket = self.ticket(slot);
        File::create_new(&ticket.marker)?.sync_all()?;
        Ok(ticket)
    }

    // Complete independent steps even when an OS handle is still busy.
    // Never remove an unrecognized file, nor discard a failed deletion.
    pub fn clean(&mut self, delete: &impl Fn(&str) -> io::Result<()>) -> io::Result<()> {
        for slot in 1..=SLOTS {
            let ticket = self.ticket(slot);
            if plain(&ticket.marker).is_ok_and(|m| m.is_file() && m.len() == 0) {
                let _ = ticket.release(delete);
            }
        }
        let image = self.image();
        if plain(&image).is_ok_and(|m| m.is_dir()) {
            let exe = image.join("play-helper.exe");
            if plain(&exe).is_ok_and(|m| m.is_file()) {
                fs::remove_file(exe)?;
            }
            fs::remove_dir(image)?;
        }
        for item in fs::read_dir(&self.dir)? {
            if item?.file_name() != "owner" {
                return Err(io::Error::other("staging cleanup pending"));
            }
        }
        fs::remove_file(self.dir.join("owner"))?;
        drop(self.owner.take());
        fs::remove_dir(&self.dir)
    }
}

pub(super) fn recover(root: &Path, delete: impl Fn(&str) -> io::Result<()>) -> io::Result<()> {
    plain(root)?;
    for item in fs::read_dir(root)? {
        if let Ok(mut lease) = Lease::claim(item?.path()) {
            let _ = lease.clean(&delete);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
