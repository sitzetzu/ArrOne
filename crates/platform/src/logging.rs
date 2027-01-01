//! JSON log files in `%LOCALAPPDATA%\ArrOne\logs`.

use std::{io, path::PathBuf};
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::{fmt::MakeWriter, EnvFilter};

/// Every line passes `redact` before it reaches the disk.
struct Redacting<M> {
    inner: M,
    redact: fn(&str) -> String,
}

struct Line<W> {
    out: W,
    redact: fn(&str) -> String,
}

impl<W: io::Write> io::Write for Line<W> {
    // The formatter writes one whole event per call.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let clean = (self.redact)(&String::from_utf8_lossy(buf));
        self.out.write_all(clean.as_bytes())?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

impl<'a, M: MakeWriter<'a>> MakeWriter<'a> for Redacting<M> {
    type Writer = Line<M::Writer>;

    fn make_writer(&'a self) -> Self::Writer {
        Line {
            out: self.inner.make_writer(),
            redact: self.redact,
        }
    }
}

/// `name` is the file prefix, one per binary. Level comes from `ARRONE_LOG`.
pub fn init_logging(name: &str, redact: fn(&str) -> String) -> Result<PathBuf, String> {
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or("LOCALAPPDATA is not set")?
        .join("ArrOne")
        .join("logs");
    // The appender complains on stderr if it prunes a folder that does not exist yet.
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // shortcut: rotates daily and keeps 7 files, no size cap; add one if a poller starts logging.
    let file = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(name)
        .filename_suffix("jsonl")
        .max_log_files(7)
        .build(&dir)
        .map_err(|e| e.to_string())?;
    let filter = EnvFilter::try_from_env("ARRONE_LOG").unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .with_writer(Redacting {
            inner: file,
            redact,
        })
        .try_init()
        .map_err(|e| e.to_string())?;
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(code = "PANIC", "{info}");
        previous(info);
    }));
    Ok(dir)
}
