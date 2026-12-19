//! **Owner: lane UIC.** The plugin's reader of the sound files dropped on the editor's cards ([`SoundWorker`]; the
//! editor's side is `enth_ui::editor::sounds`, docs/editor.md, "Sound files").
//!
//! - **An `enth-sounds` thread**, spawned at the first job and stopped when the worker drops (the editor app owns it,
//!   so an unload stops it). It runs each job with `enth_import::run`, the code `enth asset add` and `enth spectrum`
//!   run, and never takes the session lock: results go to a list the editor takes at the top of a frame (inside its
//!   lock, as every frame runs), and each asks the open window for a repaint.
//! - **Never on the audio thread, never blocking the editor or the host:** [`SoundReader::start`] queues the job and
//!   returns; [`SoundReader::finished`] takes what is there. A job reads at most the file's first 60 s
//!   (`MAX_DECODE_S`); the decoder polls the worker's stop flag between chunks and at every read of the file, so a
//!   drop never waits for a long file. The unload (the editor app's drop, on the host's thread) waits at most
//!   [`JOIN_WAIT`] for the thread: one still running then waits in the file system (a file on a stalled network
//!   mount, a pipe nobody writes), and is left to end by itself when that wait does (review 6, F2, lane FXD).
//! - **A panicking job** is posted as an error (the crash hook, where installed, writes its file) and the thread goes
//!   on.

use std::collections::VecDeque;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use enth_import::{ImportError, Job, Read};
use enth_ui::editor::sounds::{SoundReader, Ticket};
use parking_lot::{Condvar, Mutex};

type Done = (Ticket, Result<Read, ImportError>);

struct Inner {
    queue: Mutex<VecDeque<(Ticket, Job)>>,
    wake: Condvar,
    quit: AtomicBool,
    done: Mutex<Vec<Done>>,
    repaint: Mutex<Option<egui::Context>>,
    /// Jobs finished (tests).
    finished: AtomicUsize,
}

/// How long the worker's drop (the unload, on the host's thread) waits for the thread to end. A job sees the stop at
/// its next read of the file or the decoder's next chunk, within milliseconds; a thread still running after this
/// waits in the file system, and is not joined (see [`SoundWorker::stop`]).
pub const JOIN_WAIT: Duration = Duration::from_millis(500);

/// The plugin's sound reader (see the [module docs](self)). Cloning gives another handle on the same thread: the
/// editor holds one, the editor app another (to hand it the window's context).
#[derive(Clone)]
pub struct SoundWorker {
    inner: Arc<Inner>,
    thread: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl std::fmt::Debug for SoundWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoundWorker")
            .field("thread", &self.thread.lock().is_some())
            .finish_non_exhaustive()
    }
}

impl Default for SoundWorker {
    fn default() -> Self {
        SoundWorker::new()
    }
}

impl SoundWorker {
    /// No thread yet.
    pub fn new() -> Self {
        SoundWorker {
            inner: Arc::new(Inner {
                queue: Mutex::new(VecDeque::new()),
                wake: Condvar::new(),
                quit: AtomicBool::new(false),
                done: Mutex::new(Vec::new()),
                repaint: Mutex::new(None),
                finished: AtomicUsize::new(0),
            }),
            thread: Arc::new(Mutex::new(None)),
        }
    }

    /// The open editor's context (at `build()`), or none (at close): every result asks it for a repaint.
    pub fn set_repaint(&self, ctx: Option<egui::Context>) {
        *self.inner.repaint.lock() = ctx;
    }

    /// Whether the thread exists (spawned at the first job).
    pub fn thread_started(&self) -> bool {
        self.thread.lock().is_some()
    }

    /// Jobs finished so far.
    pub fn finished_jobs(&self) -> usize {
        self.inner.finished.load(Ordering::Acquire)
    }

    /// Stop: the running job stops at its next read of the file or the decoder's next chunk, the thread ends and is
    /// joined, all within [`JOIN_WAIT`]. A thread that has not ended by then is blocked in the file system (opening or
    /// reading a file on a stalled network mount, a pipe nobody writes), where no flag reaches it, and joining it would
    /// block the host's thread for as long (review 6, F2): it is left to end by itself, which it does as soon as that
    /// call returns (it holds only its `Arc` of the queues and the flag, which is set).
    ///
    /// Such a thread runs the plugin library's code. With glibc the library is never unmapped once a Rust thread has
    /// run in it: glibc keeps a library whose threads registered thread-local destructors (every std thread does) for
    /// the rest of the process (measured by lane FXD, glibc 2.39 and Rust 1.99.1: a cdylib stays mapped after
    /// `dlclose` once it spawned a thread, and is unmapped when it spawned none). On Windows and macOS this is not
    /// verified: a host that unloads the library while such a thread still waits would crash when the wait ends.
    pub fn stop(&self) {
        self.inner.quit.store(true, Ordering::Release);
        {
            let _queue = self.inner.queue.lock();
            self.inner.wake.notify_all();
        }
        let Some(thread) = self.thread.lock().take() else {
            return;
        };
        let start = Instant::now();
        while !thread.is_finished() {
            if start.elapsed() >= JOIN_WAIT {
                return; // dropping the handle detaches the thread
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let _ = thread.join();
    }
}

impl SoundReader for SoundWorker {
    fn start(&mut self, ticket: Ticket, job: Job) {
        self.inner.queue.lock().push_back((ticket, job));
        self.inner.wake.notify_one();
        let mut thread = self.thread.lock();
        if thread.is_none() && !self.inner.quit.load(Ordering::Acquire) {
            let inner = Arc::clone(&self.inner);
            // A thread that cannot start leaves the job queued: the card keeps saying "Reading" rather than the host
            // crashing.
            *thread = std::thread::Builder::new()
                .name("enth-sounds".to_owned())
                .spawn(move || work(&inner))
                .ok();
        }
    }

    fn finished(&mut self) -> Vec<Done> {
        std::mem::take(&mut *self.inner.done.lock())
    }
}

/// The handle the editor app keeps: dropping it (the app's drop, at unload) stops and joins the thread.
#[derive(Debug, Default)]
pub struct SoundWorkerOwner(pub SoundWorker);

impl Drop for SoundWorkerOwner {
    fn drop(&mut self) {
        self.0.stop();
    }
}

/// The thread: one job at a time until the worker stops.
fn work(inner: &Inner) {
    loop {
        let (ticket, job) = {
            let mut queue = inner.queue.lock();
            loop {
                if inner.quit.load(Ordering::Acquire) {
                    return;
                }
                if let Some(next) = queue.pop_front() {
                    break next;
                }
                inner.wake.wait(&mut queue);
            }
        };
        let stop = || inner.quit.load(Ordering::Acquire);
        let result = panic::catch_unwind(AssertUnwindSafe(|| enth_import::run(&job, &stop)))
            .unwrap_or_else(|_| {
                Err(ImportError::failed(
                    "reader_failed",
                    "reading the file failed inside the plugin",
                    "try the file again; if it fails again, convert it to WAV",
                ))
            });
        inner.done.lock().push((ticket, result));
        inner.finished.fetch_add(1, Ordering::AcqRel);
        if let Some(ctx) = inner.repaint.lock().as_ref() {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::print_stdout,
    reason = "tests write the sound files they read and time the editor's frames"
)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Patch};
    use enth_session::Session;
    use enth_ui::Theme;
    use enth_ui::editor::cards::Intent;
    use enth_ui::editor::sounds::{SoundIntent, Target};

    use super::*;
    use crate::editor::Glue;

    /// A 24-bit stereo WAV of a tone with eight harmonics, `secs` long at `rate`.
    fn write_tone(path: &Path, rate: u32, secs: f64) {
        let n = (secs * f64::from(rate)) as usize;
        let data = (n * 6) as u32;
        let mut b = Vec::with_capacity(44 + n * 6);
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * 6).to_le_bytes());
        b.extend_from_slice(&6u16.to_le_bytes());
        b.extend_from_slice(&24u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&data.to_le_bytes());
        for i in 0..n {
            let t = i as f64 / f64::from(rate);
            let s: f64 = (1..=8)
                .map(|k| {
                    0.5f64.powi(k - 1) * (std::f64::consts::TAU * 220.0 * f64::from(k) * t).sin()
                })
                .sum();
            let v = ((s * 0.4) * 8_388_607.0) as i32;
            for _ in 0..2 {
                b.extend_from_slice(&v.to_le_bytes()[..3]);
            }
        }
        std::fs::write(path, b).unwrap();
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("enth-uic-sounds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn wait_for(worker: &SoundWorker, jobs: usize) {
        let start = Instant::now();
        while worker.finished_jobs() < jobs {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "the worker is stuck"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_job_runs_on_the_enth_sounds_thread_and_dropping_the_owner_joins_it() {
        let dir = scratch("thread");
        let wav = dir.join("tone.wav");
        write_tone(&wav, 48_000, 0.5);
        let owner = SoundWorkerOwner::default();
        let mut worker = owner.0.clone();
        assert!(!worker.thread_started(), "no thread before the first job");
        worker.start(7, Job::Asset { path: wav.clone() });
        assert!(worker.thread_started());
        wait_for(&worker, 1);
        let done = worker.finished();
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].0, 7);
        assert!(matches!(&done[0].1, Ok(Read::Asset(_))));
        assert!(worker.finished().is_empty(), "taken once");
        // A missing file is the CLI's error.
        worker.start(
            8,
            Job::Asset {
                path: dir.join("missing.wav"),
            },
        );
        wait_for(&worker, 2);
        let done = worker.finished();
        assert_eq!(done[0].1.as_ref().unwrap_err().code, "file_not_found");
        drop(owner);
        assert!(
            !worker.thread_started(),
            "the owner's drop joined the thread"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Drops `owner` on a thread of its own, as a host's main thread drops the editor app at unload, and waits up to
    /// `limit` for the drop to return: how long it took, or `None` if it had not returned by then (it is left to finish).
    /// Only the Unix tests below use it (a symlink to `/dev/zero`, a FIFO), so on Windows it would be dead code.
    #[cfg(unix)]
    fn unload_within(
        owner: SoundWorkerOwner,
        limit: Duration,
    ) -> (Option<Duration>, std::thread::JoinHandle<Duration>) {
        let unload = std::thread::spawn(move || {
            let start = Instant::now();
            drop(owner);
            start.elapsed()
        });
        let start = Instant::now();
        while !unload.is_finished() && start.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(5));
        }
        let took = unload.is_finished().then(|| start.elapsed());
        (took, unload)
    }

    /// Review 6, F2: an unload while a file is read that never ends and holds no frame (`/dev/zero` named `.mp3`; the
    /// MP3 reader looks for a first frame for as long as it reads): the read sees the stop and the unload returns at
    /// once.
    #[cfg(unix)]
    #[test]
    fn f2_an_unload_while_a_file_is_read_to_no_end_returns_at_once() {
        let dir = scratch("f2-zero");
        let zero = dir.join("zero.mp3");
        std::os::unix::fs::symlink("/dev/zero", &zero).unwrap();
        let owner = SoundWorkerOwner::default();
        let mut worker = owner.0.clone();
        worker.start(1, Job::Asset { path: zero });
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(worker.finished_jobs(), 0, "still reading");
        let (took, _unload) = unload_within(owner, Duration::from_secs(10));
        let took = took.expect("the unload waited 10 s for a read that never polled the stop");
        assert!(
            took < JOIN_WAIT,
            "{took:?}: the read saw the stop, and the thread was joined"
        );
        assert_eq!(worker.finished_jobs(), 1, "the job ended");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Review 6, F2: an unload while the thread waits in the file system (a pipe nobody writes, as a stalled network
    /// mount: `File::open` blocks until a writer comes). The unload gives up on the thread after half a second instead
    /// of blocking the host's thread; the thread ends by itself once the open returns.
    #[cfg(target_os = "linux")]
    #[test]
    fn f2_an_unload_never_waits_on_a_file_that_does_not_open() {
        use std::os::unix::fs::OpenOptionsExt;
        let dir = scratch("f2-fifo");
        let fifo = dir.join("stalled.wav");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success());
        let owner = SoundWorkerOwner::default();
        let mut worker = owner.0.clone();
        worker.start(1, Job::Asset { path: fifo.clone() });
        std::thread::sleep(Duration::from_millis(200));
        let (took, unload) = unload_within(owner, Duration::from_secs(5));
        // Let the stuck open return either way, so no thread is left waiting: a writer opens the pipe (O_NONBLOCK,
        // 0o4000 on Linux: it fails while no reader has it open) and closes it.
        let start = Instant::now();
        loop {
            match std::fs::OpenOptions::new()
                .write(true)
                .custom_flags(0o4000)
                .open(&fifo)
            {
                Ok(writer) => break drop(writer),
                Err(e) => {
                    assert!(start.elapsed() < Duration::from_secs(10), "no reader: {e}");
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
        let took = took.expect("the unload blocked the host's thread until the file opened");
        assert!(
            took >= JOIN_WAIT && took < JOIN_WAIT + Duration::from_secs(1),
            "{took:?}: the unload waits {JOIN_WAIT:?} for a thread stuck in the file system, then returns"
        );
        let _ = unload.join();
        wait_for(&worker, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Runs one headless egui frame of the editor over `session` and returns how long it took (the frame and its
    /// tessellation, as the window does them on the GUI thread).
    fn timed_frame(
        ctx: &egui::Context,
        glue: &mut Glue,
        session: &mut Session,
        theme: &Theme,
    ) -> Duration {
        let start = Instant::now();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                theme.size.window.default,
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            glue.frame(ui, theme, session, false);
        });
        let _ = ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
        output.textures_delta.clear();
        start.elapsed()
    }

    /// The figures docs/editor.md quotes: the editor's frames while the `enth-sounds` thread reads a 10 s file (24-bit
    /// stereo WAV at 48 kHz): as a sound (decoded whole, then refused: too long for an asset), as a profile's levels
    /// and as a bank (a window or two). Run it in release:
    /// `cargo test --release -p enth-plugin --lib sounds::tests::frame_times -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement; see the doc comment"]
    fn frame_times_while_a_ten_second_file_is_read() {
        let dir = scratch("frames");
        let long = dir.join("ten.wav");
        write_tone(&long, 48_000, 10.0);
        let fits = dir.join("two.wav");
        write_tone(&fits, 48_000, 2.5);
        let theme = Theme::dark();
        let mut patch = Patch::init();
        let m = |s: &str, k| ModuleInstance::new(ModuleId::new(s).unwrap(), k);
        patch.generators.push(m("attack1", ModuleKind::Attack));
        patch.generators.push(m("spectrum1", ModuleKind::Spectrum));
        patch.generators.push(m("partials1", ModuleKind::Partials));
        let mut session = Session::new(patch);
        let ctx = egui::Context::default();
        theme.apply(&ctx);
        let worker = SoundWorkerOwner::default();
        let mut glue = Glue::new(&theme);
        glue.sounds_mut().set_reader(Box::new(worker.0.clone()));
        // Warm up: the first frames lay out fonts and build the cards.
        let mut idle = Vec::new();
        for _ in 0..60 {
            idle.push(timed_frame(&ctx, &mut glue, &mut session, &theme));
        }
        idle.drain(..20);
        let stats = |v: &mut Vec<Duration>| {
            v.sort();
            let ms = |d: Duration| d.as_secs_f64() * 1000.0;
            (
                ms(v[v.len() / 2]),
                ms(v[v.len() * 95 / 100]),
                ms(*v.last().unwrap()),
                v.len(),
            )
        };
        println!(
            "idle frames: median {:.2} ms, p95 {:.2} ms, max {:.2} ms ({} frames)",
            stats(&mut idle).0,
            stats(&mut idle).1,
            stats(&mut idle).2,
            idle.len()
        );
        for (name, module, target, path) in [
            (
                "10 s as a sound (decoded, then too long)",
                "attack1",
                Target::Sound,
                &long,
            ),
            (
                "10 s as profile A",
                "spectrum1",
                Target::Profile(false),
                &long,
            ),
            ("10 s as a bank", "partials1", Target::Bank, &long),
            ("2.5 s as a sound (stored)", "attack1", Target::Sound, &fits),
        ] {
            let before = worker.0.finished_jobs();
            let start = Instant::now();
            glue.apply(
                &mut session,
                vec![Intent::Sound(SoundIntent::Drop {
                    module: ModuleId::new(module).unwrap(),
                    target,
                    path: path.clone(),
                })],
                false,
            );
            let mut frames = Vec::new();
            while worker.0.finished_jobs() == before {
                frames.push(timed_frame(&ctx, &mut glue, &mut session, &theme));
                assert!(start.elapsed() < Duration::from_secs(120), "stuck");
            }
            let read = start.elapsed();
            // The frame that applies the result.
            let apply = timed_frame(&ctx, &mut glue, &mut session, &theme);
            let n = frames.len();
            let (median, p95, max, _) = if n > 0 {
                stats(&mut frames)
            } else {
                (0.0, 0.0, 0.0, 0)
            };
            println!(
                "{name}: read in {:.0} ms; {n} frames meanwhile: median {median:.2} ms, p95 {p95:.2} ms, max {max:.2} ms; the frame that applied it {:.2} ms",
                read.as_secs_f64() * 1000.0,
                apply.as_secs_f64() * 1000.0
            );
        }
        let error = glue
            .sounds_mut()
            .file_state(&ModuleId::new("attack1").unwrap());
        println!("attack1 after: {error:?}");
        assert!(
            session
                .patch()
                .assets
                .uses
                .contains_key(&ModuleId::new("attack1").unwrap())
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
