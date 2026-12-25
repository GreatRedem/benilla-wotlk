//! The page's disk: the player's own game folder, which is only read, and beside it what the
//! program writes, which the page keeps for the next visit. The paths and their rules are
//! `web/sys.js`'s; this turns them into what `std::fs` is made of.

use crate::ffi::OsString;
use crate::fmt;
use crate::fs::TryLockError;
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut, SeekFrom};
use crate::path::{Path, PathBuf};
use crate::sync::Arc;
use crate::sync::atomic::{AtomicU64, Ordering::Relaxed};
pub use crate::sys::fs::common::{Dir, copy, exists, remove_dir_all};
use crate::sys::pal::page;
use crate::sys::time::SystemTime;
use crate::sys::unsupported;

struct Handle(i32);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { page::file_close(self.0) };
    }
}

pub struct File {
    file: Arc<Handle>,
    at: Arc<AtomicU64>,
    append: bool,
}

#[derive(Clone)]
pub struct FileAttr {
    folder: bool,
    size: u64,
    changed: f64,
}

pub struct ReadDir {
    dir: i32,
    root: Arc<PathBuf>,
}

pub struct DirEntry {
    root: Arc<PathBuf>,
    name: OsString,
}

#[derive(Clone, Debug)]
pub struct OpenOptions(u32);

#[derive(Copy, Clone, Debug, Default)]
pub struct FileTimes {}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FilePermissions(bool);

#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct FileType(bool);

#[derive(Debug)]
pub struct DirBuilder {}

fn bytes(path: &Path) -> &[u8] {
    path.as_os_str().as_encoded_bytes()
}

fn done(answer: i32) -> io::Result<()> {
    page::count(answer).map(drop)
}

fn attr(call: impl FnOnce(*mut f64) -> i32) -> io::Result<FileAttr> {
    let mut out = [0f64; 3];
    done(call(out.as_mut_ptr()))?;
    Ok(FileAttr { folder: out[0] == 1.0, size: out[1] as u64, changed: out[2] })
}

impl FileAttr {
    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn perm(&self) -> FilePermissions {
        FilePermissions(false)
    }

    pub fn file_type(&self) -> FileType {
        FileType(self.folder)
    }

    pub fn modified(&self) -> io::Result<SystemTime> {
        Ok(SystemTime::from_epoch_ms(self.changed))
    }

    pub fn accessed(&self) -> io::Result<SystemTime> {
        self.modified()
    }

    pub fn created(&self) -> io::Result<SystemTime> {
        self.modified()
    }
}

impl FilePermissions {
    pub fn readonly(&self) -> bool {
        self.0
    }

    pub fn set_readonly(&mut self, readonly: bool) {
        self.0 = readonly;
    }
}

impl FileTimes {
    pub fn set_accessed(&mut self, _t: SystemTime) {}
    pub fn set_modified(&mut self, _t: SystemTime) {}
}

impl FileType {
    pub fn is_dir(&self) -> bool {
        self.0
    }

    pub fn is_file(&self) -> bool {
        !self.0
    }

    pub fn is_symlink(&self) -> bool {
        false
    }
}

impl fmt::Debug for ReadDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.root, f)
    }
}

impl Iterator for ReadDir {
    type Item = io::Result<DirEntry>;

    fn next(&mut self) -> Option<io::Result<DirEntry>> {
        let mut name = vec![0u8; page::TEXT_MOST];
        let len = unsafe { page::dir_next(self.dir, name.as_mut_ptr(), name.len()) };
        name.truncate(usize::try_from(len).ok()?);
        let name = String::from_utf8(name).ok()?.into();
        Some(Ok(DirEntry { root: self.root.clone(), name }))
    }
}

impl Drop for ReadDir {
    fn drop(&mut self) {
        unsafe { page::dir_close(self.dir) };
    }
}

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.root.join(&self.name)
    }

    pub fn file_name(&self) -> OsString {
        self.name.clone()
    }

    pub fn metadata(&self) -> io::Result<FileAttr> {
        stat(&self.path())
    }

    pub fn file_type(&self) -> io::Result<FileType> {
        self.metadata().map(|attr| attr.file_type())
    }
}

impl OpenOptions {
    pub fn new() -> OpenOptions {
        OpenOptions(0)
    }

    fn put(&mut self, flag: u32, on: bool) {
        self.0 = if on { self.0 | flag } else { self.0 & !flag };
    }

    pub fn read(&mut self, on: bool) {
        self.put(page::READ, on);
    }

    pub fn write(&mut self, on: bool) {
        self.put(page::WRITE, on);
    }

    pub fn append(&mut self, on: bool) {
        self.put(page::APPEND, on);
    }

    pub fn truncate(&mut self, on: bool) {
        self.put(page::TRUNCATE, on);
    }

    pub fn create(&mut self, on: bool) {
        self.put(page::CREATE, on);
    }

    pub fn create_new(&mut self, on: bool) {
        self.put(page::CREATE_NEW, on);
    }
}

impl File {
    pub fn open(path: &Path, opts: &OpenOptions) -> io::Result<File> {
        let path = bytes(path);
        let file = page::count(unsafe { page::file_open(path.as_ptr(), path.len(), opts.0) })?;
        Ok(File {
            file: Arc::new(Handle(file as i32)),
            at: Arc::new(AtomicU64::new(0)),
            append: opts.0 & page::APPEND != 0,
        })
    }

    fn len(&self) -> u64 {
        unsafe { page::file_size(self.file.0) as u64 }
    }

    pub fn file_attr(&self) -> io::Result<FileAttr> {
        attr(|out| unsafe { page::file_attr(self.file.0, out) })
    }

    pub fn fsync(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn datasync(&self) -> io::Result<()> {
        Ok(())
    }

    // One tab is one program, and no other opens what it keeps.
    pub fn lock(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn lock_shared(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn try_lock(&self) -> Result<(), TryLockError> {
        Ok(())
    }

    pub fn try_lock_shared(&self) -> Result<(), TryLockError> {
        Ok(())
    }

    pub fn unlock(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn truncate(&self, size: u64) -> io::Result<()> {
        done(unsafe { page::file_truncate(self.file.0, size as f64) })
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        let at = self.at.load(Relaxed);
        let read = page::count(unsafe {
            page::file_read(self.file.0, at as f64, buf.as_mut_ptr(), buf.len())
        })?;
        self.at.store(at + read as u64, Relaxed);
        Ok(read)
    }

    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        io::default_read_vectored(|buf| self.read(buf), bufs)
    }

    pub fn is_read_vectored(&self) -> bool {
        false
    }

    pub fn read_buf(&self, cursor: BorrowedCursor<'_, u8>) -> io::Result<()> {
        io::default_read_buf(|buf| self.read(buf), cursor)
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        let at = if self.append { self.len() } else { self.at.load(Relaxed) };
        let wrote = page::count(unsafe {
            page::file_write(self.file.0, at as f64, buf.as_ptr(), buf.len())
        })?;
        self.at.store(at + wrote as u64, Relaxed);
        Ok(wrote)
    }

    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|buf| self.write(buf), bufs)
    }

    pub fn is_write_vectored(&self) -> bool {
        false
    }

    pub fn flush(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn seek(&self, pos: SeekFrom) -> io::Result<u64> {
        let at = match pos {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.load(Relaxed).checked_add_signed(by),
            SeekFrom::End(by) => self.len().checked_add_signed(by),
        };
        let at = at.ok_or(io::ErrorKind::InvalidInput)?;
        self.at.store(at, Relaxed);
        Ok(at)
    }

    pub fn size(&self) -> Option<io::Result<u64>> {
        Some(Ok(self.len()))
    }

    pub fn tell(&self) -> io::Result<u64> {
        Ok(self.at.load(Relaxed))
    }

    pub fn duplicate(&self) -> io::Result<File> {
        Ok(File { file: self.file.clone(), at: self.at.clone(), append: self.append })
    }

    pub fn set_permissions(&self, _perm: FilePermissions) -> io::Result<()> {
        Ok(())
    }

    pub fn set_times(&self, _times: FileTimes) -> io::Result<()> {
        Ok(())
    }
}

impl DirBuilder {
    pub fn new() -> DirBuilder {
        DirBuilder {}
    }

    pub fn mkdir(&self, path: &Path) -> io::Result<()> {
        let path = bytes(path);
        done(unsafe { page::dir_make(path.as_ptr(), path.len()) })
    }
}

impl fmt::Debug for File {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("File").field("file", &self.file.0).finish()
    }
}

pub fn readdir(path: &Path) -> io::Result<ReadDir> {
    let name = bytes(path);
    let dir = page::count(unsafe { page::dir_open(name.as_ptr(), name.len()) })?;
    Ok(ReadDir { dir: dir as i32, root: Arc::new(path.to_path_buf()) })
}

pub fn unlink(path: &Path) -> io::Result<()> {
    let path = bytes(path);
    done(unsafe { page::file_remove(path.as_ptr(), path.len()) })
}

pub fn rename(old: &Path, new: &Path) -> io::Result<()> {
    let (old, new) = (bytes(old), bytes(new));
    done(unsafe { page::file_rename(old.as_ptr(), old.len(), new.as_ptr(), new.len()) })
}

pub fn set_perm(_p: &Path, _perm: FilePermissions) -> io::Result<()> {
    Ok(())
}

pub fn set_times(_p: &Path, _times: FileTimes) -> io::Result<()> {
    Ok(())
}

pub fn set_times_nofollow(_p: &Path, _times: FileTimes) -> io::Result<()> {
    Ok(())
}

pub fn rmdir(path: &Path) -> io::Result<()> {
    let path = bytes(path);
    done(unsafe { page::dir_remove(path.as_ptr(), path.len()) })
}

pub fn readlink(_p: &Path) -> io::Result<PathBuf> {
    unsupported()
}

pub fn symlink(_original: &Path, _link: &Path) -> io::Result<()> {
    unsupported()
}

pub fn link(_src: &Path, _dst: &Path) -> io::Result<()> {
    unsupported()
}

pub fn stat(path: &Path) -> io::Result<FileAttr> {
    let path = bytes(path);
    attr(|out| unsafe { page::file_stat(path.as_ptr(), path.len(), out) })
}

pub fn lstat(path: &Path) -> io::Result<FileAttr> {
    stat(path)
}

/// There are no links here, so a path that is there is its own.
pub fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    stat(path)?;
    crate::path::absolute(path)
}
