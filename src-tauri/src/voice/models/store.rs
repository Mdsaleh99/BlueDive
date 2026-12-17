//! Which models are downloaded, and where.
//!
//! A model folder only counts as installed when a `.complete` marker was written after the last
//! file arrived **and** every file is still there. A download that was cancelled, crashed or
//! lost a file therefore never looks installed, and the engines never try to load half a model.

use super::catalog::{VoiceModel, catalog, find_model};
use crate::voice::VoiceError;
use std::io::ErrorKind;
use std::path::PathBuf;

/// The file that says every file of a model arrived.
const COMPLETE_MARKER: &str = ".complete";

/// The folder with all downloaded models.
#[derive(Debug, Clone)]
pub struct ModelStore {
    root: PathBuf,
}

impl ModelStore {
    /// Models live in subfolders of `root`, one per model id.
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Where the files of `id` are, if `id` is a known model.
    pub fn model_directory(&self, id: &str) -> Option<PathBuf> {
        find_model(id).map(|model| self.root.join(model.id))
    }

    /// A folder for a download in progress. It is moved into place only when complete.
    pub fn staging_directory(&self, id: &str) -> Option<PathBuf> {
        find_model(id).map(|model| self.root.join(".downloading").join(model.id))
    }

    /// True when the model's marker exists and every one of its files is present.
    pub fn is_installed(&self, id: &str) -> bool {
        let Some(model) = find_model(id) else {
            return false;
        };
        self.has_every_file(model)
    }

    fn has_every_file(&self, model: &VoiceModel) -> bool {
        let folder = self.root.join(model.id);
        folder.join(COMPLETE_MARKER).is_file()
            && model
                .files
                .iter()
                .all(|file| folder.join(file.local_name).is_file())
    }

    /// The identifiers of every installed model, in catalog order.
    pub fn installed_model_ids(&self) -> Vec<String> {
        catalog()
            .iter()
            .filter(|model| self.has_every_file(model))
            .map(|model| model.id.to_string())
            .collect()
    }

    /// Says that every file of `id` has arrived. Call it last, after the files are in place.
    pub fn mark_installed(&self, id: &str) -> Result<(), VoiceError> {
        let folder = self
            .model_directory(id)
            .ok_or_else(|| VoiceError::UnknownModel(id.to_string()))?;
        std::fs::write(folder.join(COMPLETE_MARKER), b"")
            .map_err(|error| VoiceError::Storage(error.to_string()))
    }

    /// Deletes a model's files. Removing a model that is not there is not an error.
    pub fn remove_model(&self, id: &str) -> Result<(), VoiceError> {
        let folder = self
            .model_directory(id)
            .ok_or_else(|| VoiceError::UnknownModel(id.to_string()))?;
        match std::fs::remove_dir_all(folder) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(VoiceError::Storage(error.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes every file of `id` and, if asked, the marker, into a fresh store.
    fn store_with(id: &str, with_marker: bool) -> (tempfile::TempDir, ModelStore) {
        let temporary = tempfile::tempdir().unwrap();
        let store = ModelStore::new(temporary.path().to_path_buf());
        let folder = store.model_directory(id).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        for file in find_model(id).unwrap().files {
            std::fs::write(folder.join(file.local_name), b"x").unwrap();
        }
        if with_marker {
            store.mark_installed(id).unwrap();
        }
        (temporary, store)
    }

    #[test]
    fn a_directory_without_the_complete_marker_is_not_installed() {
        let (_keep, store) = store_with("whisper-base", false);
        assert!(!store.is_installed("whisper-base"));
        assert!(store.installed_model_ids().is_empty());
    }

    #[test]
    fn a_marker_with_a_missing_file_is_not_installed() {
        let (_keep, store) = store_with("parakeet-v3", true);
        assert!(store.is_installed("parakeet-v3"));
        let folder = store.model_directory("parakeet-v3").unwrap();
        std::fs::remove_file(folder.join("vocab.txt")).unwrap();
        assert!(!store.is_installed("parakeet-v3"));
    }

    #[test]
    fn a_complete_model_is_listed_as_installed() {
        let (_keep, store) = store_with("whisper-base", true);
        assert_eq!(
            store.installed_model_ids(),
            vec!["whisper-base".to_string()]
        );
    }

    #[test]
    fn removing_a_model_deletes_its_directory_and_is_safe_to_repeat() {
        let (_keep, store) = store_with("whisper-base", true);
        store.remove_model("whisper-base").unwrap();
        assert!(!store.model_directory("whisper-base").unwrap().exists());
        store.remove_model("whisper-base").unwrap();
    }

    #[test]
    fn unknown_ids_have_no_directory_and_cannot_be_removed() {
        let temporary = tempfile::tempdir().unwrap();
        let store = ModelStore::new(temporary.path().to_path_buf());
        assert!(store.model_directory("../escape").is_none());
        assert!(matches!(
            store.remove_model("../escape"),
            Err(VoiceError::UnknownModel(_))
        ));
        assert!(!store.is_installed("../escape"));
    }
}
