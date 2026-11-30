//! The parts of `std::fs` and cap-std the runtime uses, over the page's file system (`web/play.js`):
//! the player's game folder, read-only and read on demand, and the files the game writes, which the
//! page keeps in the browser's storage. Paths are absolute, `/`-separated and case-sensitive like the
//! page's names; DOS case folding stays in `storage.rs`.
use super::imports as js;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

const FILE: u32 = 1;
const DIRECTORY: u32 = 2;

fn text(path: &Path) -> io::Result<String> {
    let mut parts: Vec<&str> = Vec::new();
    for component in path.components() {
        match component {
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(part) => parts.push(part.to_str().ok_or_else(invalid)?),
            Component::Prefix(_) => return Err(invalid()),
        }
    }
    Ok(format!("/{}", parts.join("/")))
}

fn invalid() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidInput)
}

/// A page status: 0 is success, negative values are I/O error kinds.
fn status(code: i32) -> io::Result<()> {
    match code {
        0.. => Ok(()),
        -2 => Err(io::Error::from(io::ErrorKind::NotFound)),
        -13 => Err(io::Error::from(io::ErrorKind::PermissionDenied)),
        -17 => Err(io::Error::from(io::ErrorKind::AlreadyExists)),
        -20 => Err(io::Error::from(io::ErrorKind::NotADirectory)),
        -21 => Err(io::Error::from(io::ErrorKind::IsADirectory)),
        _ => Err(io::Error::other("browser file system error")),
    }
}

#[derive(Clone, Debug)]
pub struct Metadata {
    kind: u32,
    len: u64,
    modified: f64,
}

impl Metadata {
    pub fn is_file(&self) -> bool {
        self.kind == FILE
    }
    pub fn is_dir(&self) -> bool {
        self.kind == DIRECTORY
    }
    pub fn len(&self) -> u64 {
        self.len
    }
    pub fn modified(&self) -> io::Result<SystemTime> {
        Ok(SystemTime::UNIX_EPOCH + Duration::from_millis(self.modified.max(0.0) as u64))
    }
    pub fn file_type(&self) -> FileType {
        FileType
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FileType;
impl FileType {
    /// The page has no links.
    pub fn is_symlink(&self) -> bool {
        false
    }
}

pub fn metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    let path = text(path.as_ref())?;
    let mut out = [0f64; 3];
    status(unsafe { js::maiko_fs_stat(path.as_ptr(), path.len(), out.as_mut_ptr()) })?;
    Ok(Metadata {
        kind: out[0] as u32,
        len: out[1] as u64,
        modified: out[2],
    })
}

pub fn is_dir(path: impl AsRef<Path>) -> bool {
    metadata(path).is_ok_and(|m| m.is_dir())
}

pub fn canonicalize(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    let path = PathBuf::from(text(path.as_ref())?);
    metadata(&path)?;
    Ok(path)
}

pub fn create_dir(path: impl AsRef<Path>) -> io::Result<()> {
    let path = text(path.as_ref())?;
    status(unsafe { js::maiko_fs_mkdir(path.as_ptr(), path.len()) })
}

pub fn remove_dir(path: impl AsRef<Path>) -> io::Result<()> {
    if !is_dir(path.as_ref()) {
        return Err(io::Error::from(io::ErrorKind::NotADirectory));
    }
    let path = text(path.as_ref())?;
    status(unsafe { js::maiko_fs_remove(path.as_ptr(), path.len()) })
}

pub fn remove_file(path: impl AsRef<Path>) -> io::Result<()> {
    let path = text(path.as_ref())?;
    status(unsafe { js::maiko_fs_remove(path.as_ptr(), path.len()) })
}

/// Renames `from` to `to`; `replace` false refuses an existing destination.
pub fn rename_with(from: &Path, to: &Path, replace: bool) -> io::Result<()> {
    let (from, to) = (text(from)?, text(to)?);
    status(unsafe {
        js::maiko_fs_rename(
            from.as_ptr(),
            from.len(),
            to.as_ptr(),
            to.len(),
            replace.into(),
        )
    })
}

pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
}

pub fn write(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?
        .write_all(bytes.as_ref())
}

pub struct DirEntry {
    parent: PathBuf,
    name: OsString,
}

impl DirEntry {
    pub fn file_name(&self) -> OsString {
        self.name.clone()
    }
    pub fn path(&self) -> PathBuf {
        self.parent.join(&self.name)
    }
    pub fn metadata(&self) -> io::Result<Metadata> {
        metadata(self.path())
    }
}

pub type ReadDir = std::vec::IntoIter<io::Result<DirEntry>>;

pub fn read_dir(path: impl AsRef<Path>) -> io::Result<ReadDir> {
    let parent = path.as_ref().to_path_buf();
    let name = text(&parent)?;
    let mut buffer = vec![0u8; 16384];
    loop {
        let needed = unsafe {
            js::maiko_fs_list(name.as_ptr(), name.len(), buffer.as_mut_ptr(), buffer.len())
        };
        status(needed)?;
        let needed = needed as usize;
        if needed <= buffer.len() {
            buffer.truncate(needed);
            break;
        }
        buffer.resize(needed, 0);
    }
    let names = std::str::from_utf8(&buffer).map_err(|_| invalid())?;
    Ok(names
        .split('\0')
        .filter(|name| !name.is_empty())
        .map(|name| {
            Ok(DirEntry {
                parent: parent.clone(),
                name: OsString::from(name),
            })
        })
        .collect::<Vec<_>>()
        .into_iter())
}

#[derive(Clone, Default, Debug)]
pub struct OpenOptions {
    read: bool,
    write: bool,
    create: bool,
    create_new: bool,
    truncate: bool,
    append: bool,
}

impl OpenOptions {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn read(&mut self, value: bool) -> &mut Self {
        self.read = value;
        self
    }
    pub fn write(&mut self, value: bool) -> &mut Self {
        self.write = value;
        self
    }
    pub fn create(&mut self, value: bool) -> &mut Self {
        self.create = value;
        self
    }
    pub fn create_new(&mut self, value: bool) -> &mut Self {
        self.create_new = value;
        self
    }
    pub fn truncate(&mut self, value: bool) -> &mut Self {
        self.truncate = value;
        self
    }
    pub fn append(&mut self, value: bool) -> &mut Self {
        self.append = value;
        self
    }
    pub fn open(&self, path: impl AsRef<Path>) -> io::Result<File> {
        let path = text(path.as_ref())?;
        let flags = u32::from(self.write || self.append)
            | u32::from(self.create) << 1
            | u32::from(self.create_new) << 2
            | u32::from(self.truncate) << 3;
        let handle = unsafe { js::maiko_fs_open(path.as_ptr(), path.len(), flags) };
        status(handle)?;
        let mut file = File {
            handle,
            position: 0,
        };
        if self.append {
            file.position = file.metadata()?.len();
        }
        Ok(file)
    }
}

/// An open file: a page handle and this handle's position.
#[derive(Debug)]
pub struct File {
    handle: i32,
    position: u64,
}

impl File {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        OpenOptions::new().read(true).open(path)
    }
    pub fn metadata(&self) -> io::Result<Metadata> {
        let mut out = [0f64; 3];
        status(unsafe { js::maiko_fs_fstat(self.handle, out.as_mut_ptr()) })?;
        Ok(Metadata {
            kind: out[0] as u32,
            len: out[1] as u64,
            modified: out[2],
        })
    }
    pub fn set_len(&self, len: u64) -> io::Result<()> {
        status(unsafe { js::maiko_fs_set_len(self.handle, len as f64) })
    }
    pub fn sync_all(&self) -> io::Result<()> {
        status(unsafe { js::maiko_fs_flush(self.handle) })
    }
    /// The same file; cap-std's conversion to a standard file.
    pub fn into_std(self) -> Self {
        self
    }
    /// Reads at `offset` without moving the position.
    pub fn read_at(&self, buffer: &mut [u8], offset: u64) -> io::Result<usize> {
        read_at(self.handle, buffer, offset)
    }
}

/// Reads what the page has of the file. Data not yet read from the player's disk is fetched first
/// when the game can wait for it; an audio callback cannot, and gets silence instead.
pub(crate) fn read_at(handle: i32, buffer: &mut [u8], offset: u64) -> io::Result<usize> {
    loop {
        let count =
            unsafe { js::maiko_fs_read(handle, offset as f64, buffer.as_mut_ptr(), buffer.len()) };
        if count != -11 {
            status(count)?;
            return Ok(count as usize);
        }
        if !super::can_wait() {
            buffer.fill(0);
            return Ok(buffer.len());
        }
        status(unsafe { js::maiko_fs_fetch(handle, offset as f64, buffer.len()) })?;
    }
}

impl Read for File {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = read_at(self.handle, buffer, self.position)?;
        self.position += count as u64;
        Ok(count)
    }
}

impl Write for File {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let count = unsafe {
            js::maiko_fs_write(
                self.handle,
                self.position as f64,
                buffer.as_ptr(),
                buffer.len(),
            )
        };
        status(count)?;
        self.position += count as u64;
        Ok(count as usize)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for File {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let target = match from {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
            SeekFrom::End(delta) => self.metadata()?.len().checked_add_signed(delta),
        };
        self.position = target.ok_or_else(invalid)?;
        Ok(self.position)
    }
}

impl Drop for File {
    fn drop(&mut self) {
        unsafe { js::maiko_fs_close(self.handle) };
    }
}

/// cap-std's directory capability, as a path: the page has no links to escape through and only
/// accepts writes below the game folder.
pub mod cap {
    use super::*;

    pub use super::OpenOptions;

    #[derive(Clone, Copy)]
    pub enum FollowSymlinks {
        No,
    }
    pub struct AmbientAuthority;
    pub fn ambient_authority() -> AmbientAuthority {
        AmbientAuthority
    }

    pub trait OpenOptionsFollowExt {
        fn follow(&mut self, follow: FollowSymlinks) -> &mut Self;
    }
    impl OpenOptionsFollowExt for OpenOptions {
        fn follow(&mut self, _: FollowSymlinks) -> &mut Self {
            self
        }
    }

    #[derive(Debug)]
    pub struct Dir(PathBuf);

    impl Dir {
        pub fn open_ambient_dir(path: impl AsRef<Path>, _: AmbientAuthority) -> io::Result<Self> {
            let path = canonicalize(path)?;
            if !is_dir(&path) {
                return Err(io::Error::from(io::ErrorKind::NotADirectory));
            }
            Ok(Self(path))
        }
        pub fn try_clone(&self) -> io::Result<Self> {
            Ok(Self(self.0.clone()))
        }
        fn child(&self, name: impl AsRef<Path>) -> io::Result<PathBuf> {
            let name = name.as_ref();
            if name == Path::new(".") {
                return Ok(self.0.clone());
            }
            match name.components().collect::<Vec<_>>().as_slice() {
                [Component::Normal(_)] => Ok(self.0.join(name)),
                _ => Err(io::Error::from(io::ErrorKind::PermissionDenied)),
            }
        }
        pub fn entries(&self) -> io::Result<ReadDir> {
            read_dir(&self.0)
        }
        pub fn open_with(&self, name: impl AsRef<Path>, options: &OpenOptions) -> io::Result<File> {
            options.open(self.child(name)?)
        }
        pub fn open_dir_nofollow(&self, name: impl AsRef<Path>) -> io::Result<Self> {
            Self::open_ambient_dir(self.child(name)?, AmbientAuthority)
        }
        pub fn create_dir(&self, name: impl AsRef<Path>) -> io::Result<()> {
            create_dir(self.child(name)?)
        }
        pub fn symlink_metadata(&self, name: impl AsRef<Path>) -> io::Result<Metadata> {
            metadata(self.child(name)?)
        }
        pub fn remove_dir(&self, name: impl AsRef<Path>) -> io::Result<()> {
            remove_dir(self.child(name)?)
        }
        pub fn remove_file(&self, name: impl AsRef<Path>) -> io::Result<()> {
            remove_file(self.child(name)?)
        }
        pub(crate) fn rename_noreplace(
            &self,
            old: &OsStr,
            to: &Dir,
            new: &OsStr,
        ) -> io::Result<()> {
            rename_with(&self.child(old)?, &to.child(new)?, false)
        }
    }
}
