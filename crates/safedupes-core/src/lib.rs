//! SafeDupes core engine: scanning, exact and perceptual duplicate
//! detection, explainable recommendations, reversible quarantine,
//! atomic manifests and disk reclamation suites.
//!
//! Deep-module design: everything above this crate (CLI, desktop GUI)
//! consumes only the public types and functions re-exported here.

pub mod cleaner;
pub mod config;
pub mod diagnostics;
pub mod errors;
pub mod findings;
pub mod grouping;
pub mod hardlink;
pub mod hashing;
pub mod manifests;
pub mod models;
pub mod perceptual;
pub mod quarantine;
pub mod recommend;
pub mod scanner;
pub mod similar;
pub mod snapshot;

pub use config::{Config, HashAlgorithm};
pub use errors::{CoreError, CoreResult};
pub use models::{
    CleanCandidate, DuplicateGroup, FileRecord, Finding, FindingKind, MoveStatus,
    PerceptualFingerprint, QuarantineAction, RestoreAction, ScanSummary, SimilarGroup,
};
pub use scanner::{Progress, ProgressSnapshot};
