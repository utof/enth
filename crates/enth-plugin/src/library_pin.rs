//! **Owner: lane PIN.** Keeps the plugin's own library loaded while a thread of ours may still run in it
//! ([`LibraryPin`], [`PinnedThread`]; docs/plugin.md, "Threads" and "The library pin").
//!
//! A host unloads the plugin's library (`dlclose`, `FreeLibrary`) once it has destroyed the last instance. A thread the
//! plugin started and could not join by then (the `enth-sounds` reader blocked in the file system: review 6, F2, lane
//! FXD) still runs the library's code, and the host crashes when that code is unmapped under it. The standard fix: the
//! thread holds a reference to the library of its own, taken before it starts, so only the last of the host's and the
//! thread's references unloads it.
//!
//! - **Taking it** ([`LibraryPin::this_library`]): the loader is asked for the image that holds this code and counts
//!   one more reference to it. Windows: `GetModuleHandleExW` with `GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS`. Unix:
//!   `dladdr` names the image, then `dlopen` of that path with `RTLD_NOLOAD`, which never loads anything and only
//!   counts.
//! - **A thread joined in time** (every unload that does not have to leave a thread behind): the joiner gives the
//!   reference back after the join, on its own thread. The host still holds the library then (the joiner runs inside
//!   the plugin's unload), so this only counts down.
//! - **A thread left running** ([`Ending::LeftRunning`]): the reference is now the thread's, and it lets go of it as
//!   its very last act.
//!   - **Windows:** `FreeLibraryAndExitThread`. If the host has unloaded the library meanwhile, this reference was the
//!     last and the call unloads it, then ends the thread inside the system's code, never returning into the library.
//!   - **Unix (Linux and macOS alike):** POSIX has no such call. After a thread's function returns, the thread still
//!     runs the library's code (std's thread start, then the thread's thread-local destructors), so a `dlclose` as its
//!     last act would return into unmapped code wherever the loader unmaps at once. So the thread **keeps** the
//!     reference: the library stays loaded until the process ends. That costs one mapping of the library, and only
//!     after an unload that had to leave a thread behind. With glibc it is what already happened (lane FXD measured
//!     that glibc never unmaps a library a Rust thread ran in, because of the thread-local destructors it registers);
//!     now it holds by our own reference rather than by glibc's and std's internals, and on macOS too.
//! - **Who lets go** is settled by `Arc::into_inner` on both sides, the owner's when it gives up waiting and the
//!   thread's after its work: exactly one of them gets the reference, in either order. A thread that got none has
//!   finished its work and only returns, so an owner that gets the reference joins it before giving it back.
//! - **Why the thread does not always end with `FreeLibraryAndExitThread`**, as C code does: a thread that ends inside
//!   its closure leaves std's join handle waiting for a result that never comes (`JoinHandle::is_finished` stays false
//!   and `join` panics), so only a thread nobody will join ends that way.

use std::ffi::c_void;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// One reference to a loaded library, counted by the OS loader: the library is not unloaded while it is held. Dropping
/// it gives the reference back (`dlclose`, `FreeLibrary`), which is only safe on a thread that does not run in that
/// library afterwards or whose library is held by someone else too (see the [module docs](self)).
#[derive(Debug)]
pub struct LibraryPin(os::Handle);

// SAFETY: the handle is a process-wide token of the loader (a `dlopen` handle, an `HMODULE`), valid on every thread.
// It is given back exactly once: by `Drop`, or by `release_on_own_thread`, which consumes the pin without running
// `Drop`. A shared reference to a pin does nothing with the handle.
unsafe impl Send for LibraryPin {}
// SAFETY: as for `Send`: nothing reachable through `&LibraryPin` calls the loader (only `Debug`, which prints the
// handle's value).
unsafe impl Sync for LibraryPin {}

/// A byte in this library's image: its address names the library to the loader.
static ANCHOR: u8 = 0;

impl LibraryPin {
    /// A reference to the library that holds this code: the plugin's binary inside its `.clap` or `.vst3` bundle.
    /// `None` when the loader gives none (a loader error, or, with glibc, code linked into a program rather than a
    /// library, as in `cargo test`): a thread then runs without one, as before. A program is never unloaded, so that
    /// is harmless.
    pub fn this_library() -> Option<Self> {
        // SAFETY: the anchor is in this library, which stays loaded during the call: this code runs in it.
        unsafe { Self::containing((&raw const ANCHOR).cast()) }
    }

    /// A reference to the loaded library whose image holds `addr`, or `None` if no library does or the loader refuses.
    ///
    /// # Safety
    ///
    /// The library holding `addr`, if any, stays loaded until this returns (another thread must not unload it during
    /// the call: the loader's name for it is read in between).
    pub unsafe fn containing(addr: *const c_void) -> Option<Self> {
        // SAFETY: the caller keeps the image loaded during the call.
        unsafe { os::acquire(addr) }.map(LibraryPin)
    }

    /// Lets go of the reference on the thread it keeps loaded, as that thread's last act: on Windows it frees the
    /// library and ends the thread in one call that never returns into the library; on Unix there is no such call, so
    /// the reference is kept until the process ends (see the [module docs](self)).
    fn release_on_own_thread(self) {
        let handle = std::mem::ManuallyDrop::new(self);
        os::release_on_own_thread(&handle.0);
    }
}

impl Drop for LibraryPin {
    fn drop(&mut self) {
        os::release(&self.0);
    }
}

/// The reference a thread and its owner share, or none ([`LibraryPin::this_library`]).
#[derive(Debug)]
struct Held(Option<LibraryPin>);

/// How [`PinnedThread::join_within`] ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// The thread ended and was joined; its reference to the library was given back on the joining thread.
    Joined,
    /// The thread was still running when the wait ran out: it was left to end by itself and holds the reference,
    /// which it lets go of as its last act.
    LeftRunning,
}

/// A thread holding a [`LibraryPin`] for as long as it runs, and its owner's handle on it: joined within a time limit
/// or left running with the reference ([module docs](self)). Dropping it without [`PinnedThread::join_within`] joins a
/// thread that has already ended and leaves one that has not.
#[derive(Debug)]
pub struct PinnedThread {
    /// The thread and the shared reference, taken by the first join.
    parts: Option<(JoinHandle<()>, Arc<Held>)>,
}

impl PinnedThread {
    /// Starts `f` on a thread made by `builder` (its name, its stack size), holding a reference to this library.
    pub fn spawn<F>(builder: thread::Builder, f: F) -> std::io::Result<Self>
    where
        F: FnOnce() + Send + 'static,
    {
        Self::spawn_holding(builder, LibraryPin::this_library(), f)
    }

    /// [`PinnedThread::spawn`] with the reference given (tests hold a library of their choice).
    fn spawn_holding<F>(
        builder: thread::Builder,
        pin: Option<LibraryPin>,
        f: F,
    ) -> std::io::Result<Self>
    where
        F: FnOnce() + Send + 'static,
    {
        // The reference is taken here, before the thread exists, so the thread never runs without it. A thread that
        // cannot start drops the closure, and this `held` is then the last: the reference goes back at once.
        let held = Arc::new(Held(pin));
        let theirs = Arc::clone(&held);
        let handle = builder.spawn(move || {
            let result = panic::catch_unwind(AssertUnwindSafe(f));
            last_act(theirs);
            if let Err(panic) = result {
                panic::resume_unwind(panic);
            }
        })?;
        Ok(PinnedThread {
            parts: Some((handle, held)),
        })
    }

    /// Waits up to `wait` for the thread to end. An ended thread is joined and its reference given back here; one
    /// still running is left with the reference ([`Ending::LeftRunning`]), never waited on longer.
    pub fn join_within(mut self, wait: Duration) -> Ending {
        self.end(wait)
    }

    fn end(&mut self, wait: Duration) -> Ending {
        let Some((handle, held)) = self.parts.take() else {
            return Ending::Joined;
        };
        let start = Instant::now();
        while !handle.is_finished() {
            if start.elapsed() >= wait {
                return match Arc::into_inner(held) {
                    // The thread still has its share: the reference is the thread's now. Dropping the handle detaches.
                    None => Ending::LeftRunning,
                    // The thread already gave up its share: its work is done and it is only returning. Join it, so the
                    // reference goes back after the thread has left the library's code.
                    Some(held) => {
                        let _ = handle.join();
                        drop(held);
                        Ending::Joined
                    }
                };
            }
            thread::sleep(Duration::from_millis(1));
        }
        let _ = handle.join();
        // The thread gave up its share before it finished (it could not get the reference: this side still had it), so
        // this is the last share and the reference goes back here.
        drop(held);
        Ending::Joined
    }
}

impl Drop for PinnedThread {
    fn drop(&mut self) {
        self.end(Duration::ZERO);
    }
}

/// The thread's side of the hand-off, after its work: if its owner left it running, the reference is the thread's to
/// let go of, and that is the thread's very last act.
fn last_act(theirs: Arc<Held>) {
    if let Some(Held(Some(pin))) = Arc::into_inner(theirs) {
        pin.release_on_own_thread();
    }
}

#[cfg(unix)]
mod os {
    use std::ffi::c_void;
    use std::mem::MaybeUninit;
    use std::ptr::NonNull;

    /// A `dlopen` handle.
    #[derive(Debug)]
    pub(super) struct Handle(NonNull<c_void>);

    /// # Safety
    ///
    /// The image holding `addr`, if any, stays loaded during the call (its path, which `dladdr` lends, is read after).
    pub(super) unsafe fn acquire(addr: *const c_void) -> Option<Handle> {
        let mut info = MaybeUninit::<libc::Dl_info>::zeroed();
        // SAFETY: `dladdr` only looks `addr` up among the loaded images and writes `info`, which is valid for writes.
        if unsafe { libc::dladdr(addr, info.as_mut_ptr()) } == 0 {
            return None;
        }
        // SAFETY: `dladdr` succeeded and filled `info`; all-zero is a valid `Dl_info` anyway (null pointers).
        let info = unsafe { info.assume_init() };
        if info.dli_fname.is_null() {
            return None;
        }
        // SAFETY: `dli_fname` is the loader's NUL-terminated path of the image, valid while the image is loaded, which
        // the caller guarantees. `RTLD_NOLOAD` loads nothing: for an image already loaded under that path it returns
        // its handle and counts one more reference. `RTLD_LAZY | RTLD_LOCAL` asks for no change to how the image is
        // bound or seen (macOS would default to `RTLD_GLOBAL` without `RTLD_LOCAL`).
        let handle = unsafe {
            libc::dlopen(
                info.dli_fname,
                libc::RTLD_LAZY | libc::RTLD_LOCAL | libc::RTLD_NOLOAD,
            )
        };
        NonNull::new(handle).map(Handle)
    }

    pub(super) fn release(handle: &Handle) {
        // SAFETY: the handle came from `dlopen` and is closed once (by the pin's `Drop`, which
        // `release_on_own_thread` skips).
        unsafe {
            libc::dlclose(handle.0.as_ptr());
        }
    }

    /// No call closes a library and ends the thread without returning into it, so the reference is kept: the caller
    /// has already skipped the pin's `Drop`.
    pub(super) fn release_on_own_thread(_handle: &Handle) {}
}

#[cfg(windows)]
mod os {
    use std::ffi::c_void;

    use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{
        FreeLibraryAndExitThread, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GetModuleHandleExW,
    };

    /// An `HMODULE` with one reference counted for it.
    #[derive(Debug)]
    pub(super) struct Handle(HMODULE);

    /// # Safety
    ///
    /// The module holding `addr`, if any, stays loaded during the call.
    pub(super) unsafe fn acquire(addr: *const c_void) -> Option<Handle> {
        let mut module: HMODULE = std::ptr::null_mut();
        // SAFETY: with `GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS` the name argument is an address inside a module, never
        // read as a string; without `GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT` the call counts one more reference,
        // given back by `release` or `release_on_own_thread`. `module` is valid for the write.
        let ok = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                addr.cast(),
                &raw mut module,
            )
        };
        (ok != 0 && !module.is_null()).then_some(Handle(module))
    }

    pub(super) fn release(handle: &Handle) {
        // SAFETY: the module's reference was counted by `acquire` and is given back once.
        unsafe {
            FreeLibrary(handle.0);
        }
    }

    /// Gives the reference back and ends the calling thread, in kernel32: if it was the library's last reference the
    /// library is unloaded, and the thread never returns into it. std's frames under the thread's closure are never
    /// returned to either; they hold only owned values (std's records of the thread: its handle and its result slot,
    /// which nobody reads, since the owner dropped its join handle), a few hundred bytes leaked once per thread left
    /// running.
    pub(super) fn release_on_own_thread(handle: &Handle) {
        // SAFETY: the reference was counted by `acquire`; the caller has skipped the pin's `Drop`, so it is given back
        // once. The thread was left running by its owner (`Ending::LeftRunning`): nobody joins it or waits for its
        // closure's result, so ending it here leaves no one waiting.
        unsafe { FreeLibraryAndExitThread(handle.0, 0) }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;

    /// Waits up to 10 s for `done`.
    fn wait_until(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(10), "{what}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// A thread blocked until `go` is set, then counting into `ran`.
    fn blocked(go: &Arc<AtomicBool>, ran: &Arc<AtomicUsize>) -> impl FnOnce() + Send + 'static {
        let (go, ran) = (Arc::clone(go), Arc::clone(ran));
        move || {
            while !go.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(1));
            }
            ran.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// The owner's side without a library to watch (`this_library` in a test binary): a thread that ends in time is
    /// joined, one that does not is left running and still finishes its work, and a panic in the thread's work is the
    /// join's, not the process's.
    #[test]
    fn a_thread_is_joined_in_time_or_left_running_to_finish_by_itself() {
        let ran = Arc::new(AtomicUsize::new(0));
        let go = Arc::new(AtomicBool::new(true));
        let quick = PinnedThread::spawn(thread::Builder::new(), blocked(&go, &ran)).unwrap();
        assert_eq!(quick.join_within(Duration::from_secs(10)), Ending::Joined);
        assert_eq!(ran.load(Ordering::Acquire), 1, "joined after its work");

        let go = Arc::new(AtomicBool::new(false));
        let stuck = PinnedThread::spawn(thread::Builder::new(), blocked(&go, &ran)).unwrap();
        let start = Instant::now();
        assert_eq!(
            stuck.join_within(Duration::from_millis(50)),
            Ending::LeftRunning
        );
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "the owner waited {:?} for a thread that would not end",
            start.elapsed()
        );
        go.store(true, Ordering::Release);
        wait_until("the thread left running never finished its work", || {
            ran.load(Ordering::Acquire) == 2
        });

        let panics =
            PinnedThread::spawn(thread::Builder::new(), || panic!("a job's panic")).unwrap();
        assert_eq!(panics.join_within(Duration::from_secs(10)), Ending::Joined);

        // Dropped without a join: an ended thread is joined, a running one left.
        let go = Arc::new(AtomicBool::new(false));
        drop(PinnedThread::spawn(thread::Builder::new(), blocked(&go, &ran)).unwrap());
        go.store(true, Ordering::Release);
        wait_until("a dropped owner's thread never finished its work", || {
            ran.load(Ordering::Acquire) == 3
        });
    }

    /// A library of glibc's that nothing loads (`libanl.so.1`: an empty stub since glibc 2.34, no constructors) and
    /// that `dlclose` really unloads, as a host's `dlclose` unloads the plugin. The probe behind this test (Python's
    /// `ctypes`, glibc 2.39) showed each step below on it.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    mod libanl {
        use std::ffi::c_void;

        const NAME: &std::ffi::CStr = c"libanl.so.1";

        /// The host's `dlopen`.
        pub fn open() -> *mut c_void {
            // SAFETY: a library of the system's, with no constructors.
            let handle = unsafe { libc::dlopen(NAME.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            assert!(!handle.is_null(), "glibc's libanl.so.1 did not load");
            handle
        }

        /// The host's `dlclose`.
        pub fn close(handle: *mut c_void) {
            // SAFETY: a handle from `open`, closed once.
            assert_eq!(unsafe { libc::dlclose(handle) }, 0);
        }

        /// Whether the library is loaded (`RTLD_NOLOAD`, whose count is given back at once).
        pub fn loaded() -> bool {
            // SAFETY: `RTLD_NOLOAD` loads nothing.
            let handle = unsafe { libc::dlopen(NAME.as_ptr(), libc::RTLD_NOW | libc::RTLD_NOLOAD) };
            if !handle.is_null() {
                close(handle);
            }
            !handle.is_null()
        }

        /// An address inside the library's image: its dynamic section, `l_ld` of its link map. glibc's
        /// `struct link_map` starts with the fields `<link.h>` makes public, each the size of a pointer: `l_addr`,
        /// `l_name`, `l_ld`, `l_next`, `l_prev`.
        pub fn inside(handle: *mut c_void) -> *const c_void {
            let mut map: *const *const c_void = std::ptr::null();
            // SAFETY: `RTLD_DI_LINKMAP` writes a `struct link_map *` into `map`; `handle` is open.
            let got = unsafe { libc::dlinfo(handle, libc::RTLD_DI_LINKMAP, (&raw mut map).cast()) };
            assert!(got == 0 && !map.is_null(), "dlinfo gave no link map");
            // SAFETY: the third pointer-sized field of the open library's link map is `l_ld`.
            unsafe { map.add(2).read() }
        }
    }

    /// Whether a thread of this process has the name `name` (Linux's `/proc/self/task/*/comm`).
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    fn thread_named(name: &str) -> bool {
        std::fs::read_dir("/proc/self/task")
            .unwrap()
            .flatten()
            .any(|task| {
                std::fs::read_to_string(task.path().join("comm"))
                    .is_ok_and(|comm| comm.trim_end() == name)
            })
    }

    /// The Unix path on a library that can really be unloaded (one test, in this order: the last step keeps the
    /// library loaded for the rest of the process, as a thread left running keeps the plugin's).
    /// 1. Without a pin the host's `dlclose` unloads it (the control).
    /// 2. A pin keeps it loaded past the host's `dlclose`, and dropping the pin unloads it.
    /// 3. A thread joined in time: the joiner gives the reference back, and the host's `dlclose` unloads it.
    /// 4. A thread left running keeps it loaded past the host's `dlclose`, still after the thread has ended.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn a_pin_keeps_its_library_loaded_until_the_thread_holding_it_is_joined() {
        assert!(
            !libanl::loaded(),
            "libanl.so.1 is already loaded: the test needs a library nothing else holds"
        );
        // 1.
        libanl::close(libanl::open());
        assert!(!libanl::loaded(), "the control: dlclose unloads it");

        // 2.
        let host = libanl::open();
        // SAFETY: the library stays open (`host`) during the call.
        let pin = unsafe { LibraryPin::containing(libanl::inside(host)) }
            .expect("dladdr and dlopen(RTLD_NOLOAD) gave no reference to an open library");
        libanl::close(host);
        assert!(libanl::loaded(), "the pin keeps it past the host's dlclose");
        drop(pin);
        assert!(!libanl::loaded(), "dropping the pin unloads it");

        // 3.
        let host = libanl::open();
        // SAFETY: as above.
        let pin = unsafe { LibraryPin::containing(libanl::inside(host)) };
        let ran = Arc::new(AtomicUsize::new(0));
        let go = Arc::new(AtomicBool::new(true));
        let thread =
            PinnedThread::spawn_holding(thread::Builder::new(), pin, blocked(&go, &ran)).unwrap();
        assert_eq!(thread.join_within(Duration::from_secs(10)), Ending::Joined);
        assert!(libanl::loaded(), "the host still has it");
        libanl::close(host);
        assert!(
            !libanl::loaded(),
            "the joiner gave the thread's reference back: the host's dlclose unloads it"
        );

        // 4.
        let host = libanl::open();
        // SAFETY: as above.
        let pin = unsafe { LibraryPin::containing(libanl::inside(host)) };
        let go = Arc::new(AtomicBool::new(false));
        let name = "enth-pin-left";
        let thread = PinnedThread::spawn_holding(
            thread::Builder::new().name(name.to_owned()),
            pin,
            blocked(&go, &ran),
        )
        .unwrap();
        assert_eq!(
            thread.join_within(Duration::from_millis(50)),
            Ending::LeftRunning
        );
        libanl::close(host);
        assert!(
            libanl::loaded(),
            "the thread left running holds it past the host's dlclose"
        );
        go.store(true, Ordering::Release);
        wait_until("the thread left running never ended", || {
            !thread_named(name)
        });
        assert_eq!(ran.load(Ordering::Acquire), 2);
        assert!(
            libanl::loaded(),
            "the thread kept its reference as it ended: no dlclose returns into a library's unmapped code"
        );
    }

    /// The Windows path, on a system DLL nothing else in the test loads (`version.dll`): a thread left running holds it
    /// past the host's `FreeLibrary` and unloads it with `FreeLibraryAndExitThread` as its last act; a thread joined in
    /// time has its reference given back by the joiner. Built by CI's cross-target clippy job; it runs only on Windows.
    #[cfg(windows)]
    #[test]
    fn a_thread_left_running_unloads_its_library_as_its_last_act() {
        use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
        use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, LoadLibraryW};

        let name: Vec<u16> = "version.dll\0".encode_utf16().collect();
        // SAFETY: `name` is NUL-terminated; looking a module up changes nothing.
        let loaded = || !unsafe { GetModuleHandleW(name.as_ptr()) }.is_null();
        let open = || -> HMODULE {
            // SAFETY: a system DLL, by a NUL-terminated name.
            let module = unsafe { LoadLibraryW(name.as_ptr()) };
            assert!(!module.is_null(), "version.dll did not load");
            module
        };
        let close = |module: HMODULE| {
            // SAFETY: a module from `open`, freed once.
            assert_ne!(unsafe { FreeLibrary(module) }, 0);
        };
        assert!(
            !loaded(),
            "version.dll is already loaded: the test needs a DLL nothing else holds"
        );
        close(open());
        assert!(!loaded(), "the control: FreeLibrary unloads it");

        let ran = Arc::new(AtomicUsize::new(0));
        let host = open();
        // SAFETY: the module is the DLL's base address, inside its image, and stays loaded (`host`) during the call.
        let pin = unsafe { LibraryPin::containing(host.cast_const()) };
        assert!(pin.is_some(), "GetModuleHandleExW gave no reference");
        let go = Arc::new(AtomicBool::new(true));
        let thread =
            PinnedThread::spawn_holding(thread::Builder::new(), pin, blocked(&go, &ran)).unwrap();
        assert_eq!(thread.join_within(Duration::from_secs(10)), Ending::Joined);
        close(host);
        assert!(!loaded(), "the joiner gave the thread's reference back");

        let host = open();
        // SAFETY: as above.
        let pin = unsafe { LibraryPin::containing(host.cast_const()) };
        let go = Arc::new(AtomicBool::new(false));
        let thread =
            PinnedThread::spawn_holding(thread::Builder::new(), pin, blocked(&go, &ran)).unwrap();
        assert_eq!(
            thread.join_within(Duration::from_millis(50)),
            Ending::LeftRunning
        );
        close(host);
        assert!(
            loaded(),
            "the thread left running holds it past the host's FreeLibrary"
        );
        go.store(true, Ordering::Release);
        wait_until(
            "the thread's FreeLibraryAndExitThread never unloaded it",
            || !loaded(),
        );
        assert_eq!(ran.load(Ordering::Acquire), 2);
    }
}
