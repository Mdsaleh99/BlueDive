//! The speech models a user can download, and where they live on disk.
//!
//! Models are never bundled in the installer: they are large, and the user should choose which
//! one to download. This module knows what exists ([`catalog`]) and what is installed
//! ([`ModelStore`]).

mod catalog;
mod download;
mod store;

pub use catalog::{LanguageSupport, ModelFamily, ModelFile, VoiceModel, catalog, find_model};
pub use download::{DownloadProgress, FileFetcher, HuggingFaceFetcher, download_model};
pub use store::ModelStore;
