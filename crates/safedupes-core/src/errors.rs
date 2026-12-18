//! Typed error hierarchy for SafeDupes core.
//!
//! Every error carries an optional `subject` (the path or manifest involved)
//! so callers can surface actionable messages instead of bare codes.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("scan error: {message} (root: {root})")]
    Scan { message: String, root: PathBuf },

    #[error("hash error: {message} (path: {path})")]
    Hash { message: String, path: PathBuf },

    #[error("file changed after scan, refusing to move: {path}")]
    FileChanged { path: PathBuf },

    #[error("file missing: {path}")]
    FileMissing { path: PathBuf },

    #[error("conflict: {message} (path: {path})")]
    Conflict { message: String, path: PathBuf },

    #[error("quarantine error: {message} (path: {path})")]
    Quarantine { message: String, path: PathBuf },

    #[error("restore error: {message} (path: {path})")]
    Restore { message: String, path: PathBuf },

    #[error("manifest error: {message}")]
    Manifest { message: String },

    #[error("cleaner guardrail tripped: {message}")]
    Guardrail { message: String },

    #[error("io error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

pub type CoreResult<T> = Result<T, CoreError>;
