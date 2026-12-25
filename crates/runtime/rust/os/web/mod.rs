//! The browser host (`web/play.js`). The page runs the game on the browser's main thread under
//! JavaScript Promise Integration: imports marked "waits" below suspend the game, return control to
//! the browser and resume the game when their promise settles. Every other import returns at once.
pub(crate) mod fs;

use self::fs::{File, Metadata, cap::Dir};
use std::ffi::{CStr, CString, OsStr, c_char, c_int, c_void};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Browser execution uses the page's single game thread.
pub(crate) fn logging_thread() -> usize {
    0
}

pub(crate) mod imports {
    #[link(wasm_import_module = "maiko")]
    unsafe extern "C" {
        pub fn maiko_fs_stat(path: *const u8, length: usize, out: *mut f64) -> i32;
        pub fn maiko_fs_fstat(handle: i32, out: *mut f64) -> i32;
        pub fn maiko_fs_list(path: *const u8, length: usize, out: *mut u8, capacity: usize) -> i32;
        pub fn maiko_fs_open(path: *const u8, length: usize, flags: u32) -> i32;
        pub fn maiko_fs_close(handle: i32);
        /// Bytes read, or -11 when that part of the file is not loaded yet.
        pub fn maiko_fs_read(handle: i32, offset: f64, out: *mut u8, length: usize) -> i32;
        /// Waits: loads that part of the file from the player's disk.
        pub fn maiko_fs_fetch(handle: i32, offset: f64, length: usize) -> i32;
        pub fn maiko_fs_write(handle: i32, offset: f64, data: *const u8, length: usize) -> i32;
        pub fn maiko_fs_set_len(handle: i32, length: f64) -> i32;
        pub fn maiko_fs_flush(handle: i32) -> i32;
        pub fn maiko_fs_mkdir(path: *const u8, length: usize) -> i32;
        pub fn maiko_fs_remove(path: *const u8, length: usize) -> i32;
        pub fn maiko_fs_rename(
            from: *const u8,
            from_length: usize,
            to: *const u8,
            to_length: usize,
            replace: u32,
        ) -> i32;
        /// Waits for the next display refresh (`requestAnimationFrame`), or for the browser's
        /// next task when `frame` is 0.
        pub fn maiko_wait(frame: u32);
        pub fn maiko_log(text: *const u8, length: usize, error: u32);
        /// Local wall-clock time: hours, minutes, seconds, hundredths.
        pub fn maiko_local_time(out: *mut u32);
        /// Local date and time of a Unix time in milliseconds: year, month, day, hour, minute, second.
        pub fn maiko_local_date(milliseconds: f64, out: *mut u32);
        pub fn maiko_exit(code: u32);
        /// The game's command line from the page, NUL-separated; returns the length needed.
        pub fn maiko_args(out: *mut u8, capacity: usize) -> usize;
    }
}

/// The game's own call stack is running and may wait: false while the page runs callbacks (audio,
/// input) during one of the game's waits.
static GAME_RUNNING: AtomicBool = AtomicBool::new(false);

pub(crate) fn can_wait() -> bool {
    GAME_RUNNING.load(Ordering::Relaxed)
}

/// Marks the game's stack as running for `body` (the page's entry point).
pub fn run_game<T>(body: impl FnOnce() -> T) -> T {
    GAME_RUNNING.store(true, Ordering::Relaxed);
    let result = body();
    GAME_RUNNING.store(false, Ordering::Relaxed);
    result
}

/// The command line the page passes (`--game-dir /game`, the player's options).
pub fn arguments() -> Vec<String> {
    let mut buffer = vec![0u8; 1024];
    let needed = unsafe { imports::maiko_args(buffer.as_mut_ptr(), buffer.len()) };
    if needed > buffer.len() {
        buffer.resize(needed, 0);
        unsafe { imports::maiko_args(buffer.as_mut_ptr(), buffer.len()) };
    }
    buffer.truncate(needed);
    String::from_utf8_lossy(&buffer)
        .split('\0')
        .filter(|argument| !argument.is_empty())
        .map(str::to_owned)
        .collect()
}

thread_local! {
    static LAST_WAIT: std::cell::Cell<Option<web_time::Instant>> = const { std::cell::Cell::new(None) };
}

/// Hands control to the browser until the next display refresh (`frame`) or its next task.
pub fn wait(frame: bool) {
    if !can_wait() {
        return;
    }
    GAME_RUNNING.store(false, Ordering::Relaxed);
    unsafe { imports::maiko_wait(frame.into()) };
    GAME_RUNNING.store(true, Ordering::Relaxed);
    LAST_WAIT.set(Some(web_time::Instant::now()));
}

/// Lets the browser run if the game has kept it waiting for a while: loading, movies and other
/// loops that poll the clock instead of presenting frames would otherwise freeze the page.
pub fn breathe() {
    let now = web_time::Instant::now();
    match LAST_WAIT.get() {
        Some(last) if now.duration_since(last).as_millis() < 50 => {}
        Some(_) => wait(false),
        None => LAST_WAIT.set(Some(now)),
    }
}

pub(crate) const NAME: &str = "Web (WebAssembly)";

pub(crate) fn os_version() -> String {
    "browser".into()
}

// Files.
pub(crate) unsafe fn path_from_c(pointer: *const c_char) -> io::Result<PathBuf> {
    if pointer.is_null() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let text = unsafe { CStr::from_ptr(pointer) }
        .to_str()
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    Ok(PathBuf::from(text))
}
pub(crate) fn path_cstring(path: &Path) -> io::Result<CString> {
    CString::new(path.to_string_lossy().as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::PermissionDenied))
}
pub(crate) fn inside(path: &Path, base: &Path) -> Option<PathBuf> {
    path.strip_prefix(base).ok().map(Path::to_path_buf)
}
pub(crate) fn sync_directory(_dir: &Dir) -> io::Result<()> {
    Ok(())
}
pub(crate) fn canonical(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(path)
}
pub(crate) fn rename_noreplace(
    source: &Dir,
    old: &OsStr,
    destination: &Dir,
    new: &OsStr,
) -> io::Result<()> {
    source.rename_noreplace(old, destination, new)
}
pub(crate) fn logical_drives() -> u32 {
    1 << 2
}
pub(crate) fn dos_timestamp(seconds: u64) -> (u16, u16) {
    let mut out = [0u32; 6];
    unsafe { imports::maiko_local_date(seconds as f64 * 1000.0, out.as_mut_ptr()) };
    let [year, month, day, hour, minute, second] = out;
    if !(1980..2108).contains(&year) {
        return (0, 0);
    }
    (
        ((hour << 11) | (minute << 5) | (second / 2)) as u16,
        (((year - 1980) << 9) | (month << 5) | day) as u16,
    )
}
pub(crate) fn file_attributes(meta: &Metadata, name: &str) -> u8 {
    u8::from(meta.is_dir()) * 16
        + u8::from(name.starts_with('.') && name != "." && name != "..") * 2
}
pub(crate) fn too_many_open_files(_error: &io::Error) -> bool {
    false
}
pub(crate) fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> io::Result<usize> {
    file.read_at(buffer, offset)
}
pub(crate) fn current_drive(_isolated: bool) -> u64 {
    2
}
pub(crate) fn select_drive(_drive: u8, _isolated: bool) -> u64 {
    3
}

// Process.
pub(crate) fn setup() {}
pub(crate) fn exit(code: u32) -> ! {
    unsafe { imports::maiko_exit(code) };
    // The page settles the game's promise with this status; nothing runs after it.
    std::process::abort()
}
pub(crate) unsafe fn lock(_pointer: *mut c_void, _size: usize, _unlock: c_int) -> c_int {
    1
}
pub(crate) fn disk(drive: u32) -> Option<(u64, u64)> {
    (drive == 0 || drive == 3).then_some((1 << 30, 2 << 30))
}
pub(crate) fn time() -> [u32; 4] {
    let mut out = [0u32; 4];
    unsafe { imports::maiko_local_time(out.as_mut_ptr()) };
    out
}

// Memory: one linear memory, all of it addressable by the game.
fn memory_size() -> usize {
    core::arch::wasm32::memory_size(0) * 65536
}
pub(crate) fn readable(address: usize, end: usize) -> c_int {
    (address >= 0x1000 && address <= end && end <= memory_size()) as c_int
}
pub(crate) fn memory() -> Option<(u64, u64)> {
    // The page caps the memory at 2 GiB, the game's address window.
    let total = 2u64 << 30;
    Some((total, total - memory_size() as u64))
}
pub(crate) fn free_ranges(start: u64, limit: u64) -> Option<Vec<(u64, u64)>> {
    let used = memory_size() as u64;
    Some(
        vec![(start.max(used), limit)]
            .into_iter()
            .filter(|(a, b)| a < b)
            .collect(),
    )
}
/// Guest blocks come from the Rust allocator; every address in the memory is a guest address.
pub(crate) fn map_any(size: usize) -> Option<usize> {
    let layout = std::alloc::Layout::from_size_align(size, 0x10000).ok()?;
    let pointer = unsafe { std::alloc::alloc_zeroed(layout) };
    (!pointer.is_null()).then_some(pointer as usize)
}
pub(crate) fn unmap(address: u64, size: usize) {
    if let Ok(layout) = std::alloc::Layout::from_size_align(size, 0x10000) {
        unsafe { std::alloc::dealloc(address as usize as *mut u8, layout) };
    }
}

// Diagnostics.
pub(crate) fn install_crash() {}
pub(crate) fn write_stderr(bytes: &[u8]) {
    unsafe { imports::maiko_log(bytes.as_ptr(), bytes.len(), 1) };
}
pub(crate) fn write_console(bytes: &[u8]) {
    unsafe { imports::maiko_log(bytes.as_ptr(), bytes.len(), 0) };
}

// The game folder is the one the player chose on the page, mounted at `/game`.
pub(crate) const GAME: &str = "/game";
pub(crate) fn default_game() -> Option<PathBuf> {
    Some(PathBuf::from(GAME))
}
pub(crate) fn remember_game(_game: &Path) -> io::Result<()> {
    Ok(())
}
/// The page mounts a GOG disc image or CD files the player chose at `/disc`.
pub(crate) fn disc_roots(_letter: u8) -> Vec<PathBuf> {
    vec![PathBuf::from("/disc")]
}
pub(crate) unsafe fn choose_game_directory(_path: *mut c_char, _capacity: usize) -> c_int {
    0
}
pub(crate) fn show_error(text: &str) {
    write_stderr(text.as_bytes());
}
