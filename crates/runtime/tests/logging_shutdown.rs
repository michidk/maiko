//! Match the game's C entry point and native atexit ordering, without game files.
#![no_main]

extern "C" fn cleanup() {
    maiko_runtime::rg_log!("native cleanup after Rust thread teardown");
}

fn check_shutdown() {
    let directory = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .env("MAIKO_TEST_NATIVE_SHUTDOWN", directory.path())
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let path = std::fs::read_dir(directory.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "log"))
        .unwrap();
    let log = std::fs::read_to_string(path).unwrap();
    assert!(log.contains("native cleanup after Rust thread teardown"));
}

#[unsafe(no_mangle)]
extern "C" fn main() -> i32 {
    if let Some(directory) = std::env::var_os("MAIKO_TEST_NATIVE_SHUTDOWN") {
        // Register before logging creates Rust's main-thread handle: this
        // callback then runs after the handle's native exit destructor.
        assert_eq!(unsafe { libc::atexit(cleanup) }, 0);
        maiko_runtime::logging::initialize_in(std::path::Path::new(&directory)).unwrap();
        maiko_runtime::rg_log!("native shutdown begins");
        unsafe { libc::exit(0) }
    }
    if std::panic::catch_unwind(check_shutdown).is_ok() {
        0
    } else {
        1
    }
}
