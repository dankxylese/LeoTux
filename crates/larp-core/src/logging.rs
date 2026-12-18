//! One tracing setup for every binary.
//!
//! Filter with `LARP_LOG` (falls back to `RUST_LOG`), e.g.
//! `LARP_LOG=larp_loader=trace,info`. A plain release build logs info
//! and above whatever the filter asks for; a build with the `diagnostics`
//! feature can log every level and by default logs the layer's own debug
//! lines too. `LARP_LOG_FILE`, an absolute path outside the source tree,
//! mirrors the same events, under the same filter, to a plain-text file it
//! replaces: a wrapper that loses the console's output (Proton and umu
//! under Wine) then still leaves the run's own lines behind.
//!
//! # Levels
//!
//! - `error`: something failed and has consequences the layer cannot
//!   cover (the device is removed, a call with no fallback fails).
//! - `warn`: something went wrong or is not supported and the layer fell
//!   back in a way that may show (a feature refused, a file missing, a view
//!   left null). Once per kind, with a count if it repeats; never for an
//!   expected event.
//! - `info`, what a release build shows: what is running (build, console,
//!   title, device, the settings and switches in effect, the upscaler),
//!   milestones (the world is running, the title exited), and the periodic
//!   frame line with the presents' timing. A few dozen lines at the start,
//!   then a few lines each report.
//! - `debug`, what a diagnostics build shows: the periodic reports of
//!   counters, once-per-kind notes, the debugging switches' states, and
//!   events that come at most a few hundred times a run.
//! - `trace`: one line per object, call or frame beyond that; shown only
//!   when `LARP_LOG` asks for it.
//!
//! # Form
//!
//! - A message starts with its subject and a colon (`copy queue: ...`,
//!   `pipelines: ...`): the thing it is about, in plain words, not the
//!   module, which the target already names.
//! - Then what happened, in plain words. A report says what it counts and
//!   over what (`per frame`, `since the last line`).
//! - Every number has a label and a unit (`sent 12.3 MB/frame`,
//!   `waited 0.4 ms`); identifiers are fields (`hash=...`).
//! - No history and no commentary: no "as before", run names, or why the
//!   code is as it is. That is for comments.
//! - A count that shows a wrong premise when it is not 0 says `expected 0`.
//! - A long report continues on lines indented two spaces; no line much
//!   past 200 characters.

use std::cell::RefCell;
use std::io::Write;
use std::sync::{OnceLock, mpsc};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt::writer::MakeWriterExt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

thread_local! {
    // Only the presenting thread's periodic report is deferred. A nested
    // scope contributes to the same batch.
    static REPORT: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
}

struct InfoWriter;

impl Write for InfoWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let buffered = REPORT.try_with(|slot| {
            let mut slot = slot.borrow_mut();
            let Some(batch) = slot.as_mut() else {
                return false;
            };
            batch.extend_from_slice(bytes);
            true
        });
        if matches!(buffered, Ok(true)) {
            Ok(bytes.len())
        } else {
            std::io::stderr().write(bytes)
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Collects informational lines until the guard drops on this thread.
/// A slow log file or launcher pipe must not hold up the next present.
/// Warnings, errors and crash output still go directly to stderr.
#[must_use]
pub fn frame_report() -> impl Drop {
    struct Guard(bool, std::marker::PhantomData<std::rc::Rc<()>>);
    impl Drop for Guard {
        fn drop(&mut self) {
            if self.0
                && let Some(batch) = REPORT.take().filter(|b| !b.is_empty())
            {
                submit(batch);
            }
        }
    }
    Guard(
        REPORT.with_borrow_mut(|slot| {
            if slot.is_some() {
                return false;
            }
            *slot = Some(Vec::new());
            true
        }),
        std::marker::PhantomData,
    )
}

fn submit(batch: Vec<u8>) {
    // Keep at most eight reports queued even if the reader stops entirely.
    const BACKLOG: usize = 8;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static OMITTED: AtomicU64 = AtomicU64::new(0);
    static QUEUE: OnceLock<Option<mpsc::SyncSender<Vec<u8>>>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(BACKLOG);
        std::thread::Builder::new()
            .name("frame reports".into())
            .spawn(move || {
                for report in rx {
                    let _ = std::io::stderr().write_all(&report);
                    let missed = OMITTED.swap(0, Relaxed);
                    if missed != 0 {
                        let _ = writeln!(
                            std::io::stderr().lock(),
                            "frame reports: skipped {missed} reports while stderr was busy"
                        );
                    }
                }
            })
            .ok()
            .map(|_| tx)
    });
    if let Some(queue) = queue {
        if queue.try_send(batch).is_err() {
            OMITTED.fetch_add(1, Relaxed);
        }
    } else {
        let _ = std::io::stderr().write_all(&batch);
    }
}

/// The most verbose level this build can log.
const CAP: LevelFilter = if cfg!(feature = "diagnostics") {
    LevelFilter::TRACE
} else {
    LevelFilter::INFO
};

/// The filter without `LARP_LOG`: info, and in a diagnostics build the
/// debug lines of the layer's own crates (every target starting `larp`).
const DEFAULT: &str = if cfg!(feature = "diagnostics") {
    "info,larp=debug"
} else {
    "info"
};

pub fn init() {
    let filter = std::env::var("LARP_LOG")
        .or_else(|_| std::env::var("RUST_LOG"))
        .ok()
        .and_then(|v| EnvFilter::try_new(v).ok())
        .unwrap_or_else(|| EnvFilter::new(DEFAULT));
    let path = std::env::var_os("LARP_LOG_FILE");
    let _ = subscriber(filter, path.as_deref().map(std::path::Path::new)).try_init();
}

/// Opens the run's own log file, replacing an earlier run's. Refused inside a
/// source tree, as every game-derived output is ([`crate::policy`]).
fn open_log(path: &std::path::Path) -> anyhow::Result<std::fs::File> {
    anyhow::ensure!(path.is_absolute(), "LARP_LOG_FILE is not an absolute path");
    crate::policy::ensure_outside_repo(path)?;
    Ok(std::fs::File::create(path)?)
}

/// The subscriber stderr and, when `path` names one, a file layer under the
/// same capability and filter. A file that cannot be opened leaves stderr
/// alone: the console is the run's log then, as without the switch.
fn subscriber(
    filter: EnvFilter,
    path: Option<&std::path::Path>,
) -> impl tracing::Subscriber + Send + Sync {
    let file = path
        .filter(|path| !path.as_os_str().is_empty())
        .and_then(|path| match open_log(path) {
            Ok(file) => Some(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(std::sync::Mutex::new(file)),
            ),
            Err(error) => {
                eprintln!("logging: cannot open {path:?}: {error}; the console keeps the run's log");
                None
            }
        });
    tracing_subscriber::registry()
        .with(CAP)
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(true)
                .with_writer(
                    std::io::stderr
                        .with_filter(|metadata| *metadata.level() != tracing::Level::INFO)
                        .or_else(|| InfoWriter),
                ),
        )
        .with(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    #[test]
    fn nested_frame_reports_keep_one_batch_until_the_outer_scope_ends() {
        let report = super::frame_report();
        let mut writer = super::InfoWriter;
        writer.write_all(b"first").unwrap();
        {
            let _nested = super::frame_report();
            writer.write_all(b"second").unwrap();
        }
        let batch = super::REPORT.take();
        drop(report);
        assert_eq!(batch.as_deref(), Some(b"firstsecond".as_slice()));
        assert!(super::REPORT.take().is_none());
    }

    /// A directory of this test's own, outside every source tree.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("larp-core-logging-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch directory");
        dir
    }

    #[test]
    fn the_named_file_mirrors_the_filtered_events_of_the_run() {
        let dir = scratch("mirror");
        let path = dir.join("last run.log");
        fs::write(&path, "previous run").unwrap();
        let sub = subscriber(EnvFilter::new("warn"), Some(&path));
        tracing::subscriber::with_default(sub, || {
            tracing::info!("filtered out");
            tracing::warn!("current run");
        });
        let log = fs::read_to_string(&path).unwrap();
        assert!(log.contains("current run"), "{log:?}");
        // The file is the run's, not its predecessor's, and it is plain text.
        assert!(!log.contains("previous run"), "{log:?}");
        assert!(!log.contains("filtered out"), "{log:?}");
        assert!(!log.contains('\x1b'), "{log:?}");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn stderr_keeps_working_when_the_file_is_off_or_refused() {
        let dir = scratch("refused");
        let inside = dir.join("tree");
        fs::create_dir(&inside).unwrap();
        fs::write(inside.join(crate::policy::ROOT_MARKER), "").unwrap();
        let refused = inside.join("last.log");
        // Nothing, an empty value and a directory are no destination; a path
        // inside a source tree is refused by the same guard as every other
        // game-derived output.
        for dest in [None, Some(Path::new("")), Some(dir.as_path()), Some(refused.as_path())] {
            let sub = subscriber(EnvFilter::new("info"), dest);
            tracing::subscriber::with_default(sub, || {
                assert!(tracing::enabled!(tracing::Level::INFO), "{dest:?}");
            });
        }
        assert!(!refused.exists(), "wrote into a source tree");
        let _ = fs::remove_dir_all(dir);
    }
}
