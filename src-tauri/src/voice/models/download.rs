//! Downloading a speech model from Hugging Face.
//!
//! Files arrive in a staging folder and are moved to the model's real folder only after the last
//! one is complete, with the completion marker written last. A cancelled, failed or crashed
//! download therefore leaves nothing that looks installed, and the staging folder is removed.

use super::catalog::{ModelFile, VoiceModel};
use super::store::ModelStore;
use crate::voice::VoiceError;
use async_trait::async_trait;
use hf_hub::HFClient;
use hf_hub::progress::{DownloadEvent, Progress, ProgressEvent, ProgressHandler};
use serde::Serialize;
use std::path::Path;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// How far a model download has come, for the Settings progress bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub model_id: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
}

/// Fetches one file of a model into a staging folder. A trait so tests need no network.
#[async_trait]
pub trait FileFetcher: Send + Sync {
    /// Leaves the file at `staging_folder/<file.local_name>`. `report_bytes` is called with the
    /// bytes of this file received so far.
    async fn fetch(
        &self,
        file: &ModelFile,
        staging_folder: &Path,
        report_bytes: Arc<dyn Fn(u64) + Send + Sync>,
    ) -> Result<(), VoiceError>;
}

/// The real fetcher: Hugging Face through the `hf-hub` crate.
#[derive(Debug, Default)]
pub struct HuggingFaceFetcher;

/// Forwards the per-file byte counts that `hf-hub` reports.
struct ByteCountForwarder {
    report_bytes: Arc<dyn Fn(u64) + Send + Sync>,
}

impl ProgressHandler for ByteCountForwarder {
    fn on_progress(&self, event: &ProgressEvent) {
        match event {
            ProgressEvent::Download(DownloadEvent::Progress { files }) => {
                if let Some(latest) = files.last() {
                    (self.report_bytes)(latest.bytes_completed);
                }
            }
            ProgressEvent::Download(DownloadEvent::AggregateProgress {
                bytes_completed, ..
            }) => (self.report_bytes)(*bytes_completed),
            _ => {}
        }
    }
}

#[async_trait]
impl FileFetcher for HuggingFaceFetcher {
    async fn fetch(
        &self,
        file: &ModelFile,
        staging_folder: &Path,
        report_bytes: Arc<dyn Fn(u64) + Send + Sync>,
    ) -> Result<(), VoiceError> {
        let (owner, name) = file
            .repository
            .split_once('/')
            .ok_or_else(|| VoiceError::Download("a model repository name is malformed".into()))?;
        let client = HFClient::new().map_err(download_error)?;
        let downloaded = client
            .model(owner, name)
            .download_file()
            .filename(file.remote_path)
            .local_dir(staging_folder)
            .progress(Progress::new(ByteCountForwarder { report_bytes }))
            .send()
            .await
            .map_err(download_error)?;

        let wanted = staging_folder.join(file.local_name);
        if downloaded != wanted {
            tokio::fs::rename(&downloaded, &wanted)
                .await
                .map_err(|error| VoiceError::Storage(error.to_string()))?;
        }
        Ok(())
    }
}

fn download_error(error: impl std::fmt::Display) -> VoiceError {
    VoiceError::Download(error.to_string())
}

/// Downloads every file of `model` and installs it. Cancelling removes everything downloaded so
/// far and returns [`VoiceError::DownloadCancelled`].
pub async fn download_model(
    model: &VoiceModel,
    store: &ModelStore,
    fetcher: &dyn FileFetcher,
    report: impl Fn(DownloadProgress) + Send + Sync + 'static,
    cancel: &CancellationToken,
) -> Result<(), VoiceError> {
    let staging = store
        .staging_directory(model.id)
        .ok_or_else(|| VoiceError::UnknownModel(model.id.to_string()))?;
    remove_folder_if_present(&staging).await?;
    tokio::fs::create_dir_all(&staging)
        .await
        .map_err(|error| VoiceError::Storage(error.to_string()))?;

    let outcome = download_into(model, fetcher, &staging, Arc::new(report), cancel).await;
    let outcome = match outcome {
        Ok(()) => install_staged_model(model, store, &staging).await,
        Err(error) => Err(error),
    };
    if outcome.is_err() {
        // Best effort: a leftover staging folder is harmless and is replaced next time.
        let _ = remove_folder_if_present(&staging).await;
    }
    outcome
}

async fn download_into(
    model: &VoiceModel,
    fetcher: &dyn FileFetcher,
    staging: &Path,
    report: Arc<dyn Fn(DownloadProgress) + Send + Sync>,
    cancel: &CancellationToken,
) -> Result<(), VoiceError> {
    let total_bytes = model.total_download_bytes();
    let mut finished_files_bytes = 0_u64;
    for file in model.files {
        let report_for_file = Arc::clone(&report);
        let model_id = model.id.to_string();
        let base = finished_files_bytes;
        let report_bytes: Arc<dyn Fn(u64) + Send + Sync> = Arc::new(move |bytes_of_this_file| {
            report_for_file(DownloadProgress {
                model_id: model_id.clone(),
                downloaded_bytes: (base + bytes_of_this_file).min(total_bytes),
                total_bytes,
            });
        });
        tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(VoiceError::DownloadCancelled),
            fetched = fetcher.fetch(file, staging, report_bytes) => fetched?,
        }
        finished_files_bytes += file.approximate_bytes;
        report(DownloadProgress {
            model_id: model.id.to_string(),
            downloaded_bytes: finished_files_bytes.min(total_bytes),
            total_bytes,
        });
    }
    Ok(())
}

/// Moves the finished staging folder into place and writes the completion marker last.
async fn install_staged_model(
    model: &VoiceModel,
    store: &ModelStore,
    staging: &Path,
) -> Result<(), VoiceError> {
    let folder = store
        .model_directory(model.id)
        .ok_or_else(|| VoiceError::UnknownModel(model.id.to_string()))?;
    remove_folder_if_present(&folder).await?;
    tokio::fs::rename(staging, &folder)
        .await
        .map_err(|error| VoiceError::Storage(error.to_string()))?;
    store.mark_installed(model.id)
}

async fn remove_folder_if_present(folder: &Path) -> Result<(), VoiceError> {
    match tokio::fs::remove_dir_all(folder).await {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(VoiceError::Storage(error.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::models::find_model;
    use std::sync::Mutex;

    /// Writes a tiny file for each requested file, reporting half and then all of its size.
    struct FakeFetcher {
        fail_on: Option<&'static str>,
    }

    #[async_trait]
    impl FileFetcher for FakeFetcher {
        async fn fetch(
            &self,
            file: &ModelFile,
            staging_folder: &Path,
            report_bytes: Arc<dyn Fn(u64) + Send + Sync>,
        ) -> Result<(), VoiceError> {
            if self.fail_on == Some(file.remote_path) {
                return Err(VoiceError::Download("the network dropped".into()));
            }
            report_bytes(file.approximate_bytes / 2);
            tokio::fs::write(staging_folder.join(file.local_name), b"x")
                .await
                .map_err(|error| VoiceError::Storage(error.to_string()))?;
            report_bytes(file.approximate_bytes);
            Ok(())
        }
    }

    /// Waits forever, so a test can cancel in the middle of a download.
    struct HangingFetcher;

    #[async_trait]
    impl FileFetcher for HangingFetcher {
        async fn fetch(
            &self,
            _file: &ModelFile,
            _staging_folder: &Path,
            _report_bytes: Arc<dyn Fn(u64) + Send + Sync>,
        ) -> Result<(), VoiceError> {
            std::future::pending().await
        }
    }

    fn new_store() -> (tempfile::TempDir, ModelStore) {
        let temporary = tempfile::tempdir().unwrap();
        let store = ModelStore::new(temporary.path().to_path_buf());
        (temporary, store)
    }

    #[tokio::test]
    async fn a_finished_download_is_installed_and_marked_complete() {
        let (_keep, store) = new_store();
        let model = find_model("parakeet-v3").unwrap();
        download_model(
            model,
            &store,
            &FakeFetcher { fail_on: None },
            |_| {},
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert!(store.is_installed("parakeet-v3"));
        assert!(!store.staging_directory("parakeet-v3").unwrap().exists());
    }

    #[tokio::test]
    async fn progress_events_add_up_across_files_and_reach_the_total() {
        let (_keep, store) = new_store();
        let model = find_model("parakeet-v3").unwrap();
        let seen = Arc::new(Mutex::new(Vec::<DownloadProgress>::new()));
        let seen_by_report = Arc::clone(&seen);
        download_model(
            model,
            &store,
            &FakeFetcher { fail_on: None },
            move |progress| seen_by_report.lock().unwrap().push(progress),
            &CancellationToken::new(),
        )
        .await
        .unwrap();

        let seen = seen.lock().unwrap();
        let totals_are_constant = seen
            .iter()
            .all(|progress| progress.total_bytes == model.total_download_bytes());
        assert!(totals_are_constant);
        let counts: Vec<u64> = seen
            .iter()
            .map(|progress| progress.downloaded_bytes)
            .collect();
        assert!(
            counts.windows(2).all(|pair| pair[0] <= pair[1]),
            "never goes backwards"
        );
        assert_eq!(counts.last().copied(), Some(model.total_download_bytes()));
    }

    #[tokio::test]
    async fn a_failed_download_leaves_no_complete_marker_and_no_staging_folder() {
        let (_keep, store) = new_store();
        let model = find_model("parakeet-v3").unwrap();
        let result = download_model(
            model,
            &store,
            &FakeFetcher {
                fail_on: Some("vocab.txt"),
            },
            |_| {},
            &CancellationToken::new(),
        )
        .await;
        assert!(matches!(result, Err(VoiceError::Download(_))));
        assert!(!store.is_installed("parakeet-v3"));
        assert!(!store.model_directory("parakeet-v3").unwrap().exists());
        assert!(!store.staging_directory("parakeet-v3").unwrap().exists());
    }

    #[tokio::test]
    async fn cancelling_removes_the_staging_folder() {
        let (_keep, store) = new_store();
        let model = find_model("whisper-base").unwrap();
        let cancel = CancellationToken::new();
        cancel.cancel();
        let result = download_model(model, &store, &HangingFetcher, |_| {}, &cancel).await;
        assert!(matches!(result, Err(VoiceError::DownloadCancelled)));
        assert!(!store.staging_directory("whisper-base").unwrap().exists());
        assert!(!store.is_installed("whisper-base"));
    }

    #[tokio::test]
    async fn downloading_again_replaces_an_older_copy() {
        let (_keep, store) = new_store();
        let model = find_model("whisper-base").unwrap();
        for _ in 0..2 {
            download_model(
                model,
                &store,
                &FakeFetcher { fail_on: None },
                |_| {},
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        }
        assert!(store.is_installed("whisper-base"));
    }
}
