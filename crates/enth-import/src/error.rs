//! Why a sound file gave nothing: the CLI's error, word for word, without its exit code.
//!
//! The CLI turns an [`ImportError`] into its `enth.error/1` one to one ([`Kind`] is the exit code: usage 2, invalid 3,
//! failed 4, not found 5), so its output did not change when the code moved here; the editor shows
//! [`message`](ImportError::message) as the one line on the card.

use crate::decode::DecodeError;

/// Which kind of error, as the CLI's exit codes group them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Arguments that cannot be understood (the CLI's exit 2).
    Usage,
    /// A file or value that is not valid (exit 3).
    Invalid,
    /// An analysis that found nothing (exit 4).
    Failed,
    /// A file that does not exist or cannot be read (exit 5).
    NotFound,
}

/// An error with the CLI's stable code, message and hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportError {
    /// The kind (the CLI's exit code).
    pub kind: Kind,
    /// The stable snake-case code (`asset_too_long`, `unknown_format`, `no_pitch`, …).
    pub code: String,
    /// What happened: the one line the editor shows.
    pub message: String,
    /// What to do about it (the CLI's `hint`; its wording names the CLI's flags).
    pub hint: String,
    /// The file it is about, as the caller shows it (the CLI's `file`).
    pub file: Option<String>,
}

impl ImportError {
    fn new(kind: Kind, code: &str, message: impl Into<String>, hint: impl Into<String>) -> Self {
        ImportError {
            kind,
            code: code.to_owned(),
            message: message.into(),
            hint: hint.into(),
            file: None,
        }
    }

    /// A usage error (the CLI's exit 2).
    pub fn usage(code: &str, message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(Kind::Usage, code, message, hint)
    }

    /// A validation error (exit 3).
    pub fn invalid(code: &str, message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(Kind::Invalid, code, message, hint)
    }

    /// An analysis that found nothing (exit 4).
    pub fn failed(code: &str, message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(Kind::Failed, code, message, hint)
    }

    /// A file that cannot be read (exit 5).
    pub fn not_found(code: &str, message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(Kind::NotFound, code, message, hint)
    }

    /// Names the file it is about.
    #[must_use]
    pub fn in_file(mut self, file: impl Into<String>) -> Self {
        self.file = Some(file.into());
        self
    }

    /// A decoder's error about the file shown as `shown` (the CLI's wording since lane AUD: a file that cannot be
    /// read is `file_not_found`; one of no format this build reads says so).
    pub fn from_decode(shown: &str, e: &DecodeError) -> Self {
        match e.code {
            "io" => Self::not_found("file_not_found", e.message.clone(), e.hint.clone()),
            "unknown_format" => Self::invalid(
                e.code,
                format!("{shown} is neither a patch nor a sound file this build reads"),
                "give patches (*.patch.json) and sound files (WAV, AIFF, FLAC, Ogg Vorbis or MP3)",
            ),
            code => Self::invalid(code, e.message.clone(), e.hint.clone()),
        }
        .in_file(shown)
    }
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ImportError {}
