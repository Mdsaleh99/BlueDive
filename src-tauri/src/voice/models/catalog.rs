//! Every speech model BlueDive can download.
//!
//! The list is fixed and written by hand, on purpose: each entry names the exact files on
//! Hugging Face, their sizes and their licence, so the user sees what they are about to download
//! and nothing is fetched from an address a web page or a model made up. Sizes and licences were
//! checked on Hugging Face on 2026-12-17.
//!
//! Moonshine is deliberately not offered: it understands English only, and every model here
//! should work for whatever language the user speaks.

use serde::Serialize;

/// Which family of engine runs the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelFamily {
    /// Whisper through whisper.cpp.
    Whisper,
    /// NVIDIA Parakeet through ONNX Runtime.
    Parakeet,
}

/// Which languages a model understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LanguageSupport {
    /// About 99 languages.
    Multilingual,
    /// 25 European languages.
    European25,
}

/// One file of a model, on Hugging Face and on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelFile {
    /// The Hugging Face repository, as `owner/name`.
    pub repository: &'static str,
    /// The file's path inside that repository.
    pub remote_path: &'static str,
    /// The name the file gets in the model's folder. Usually the same as the remote name; it
    /// differs when the engine expects another spelling.
    pub local_name: &'static str,
    /// Download size, rounded; used for progress and for showing the total to the user.
    pub approximate_bytes: u64,
}

/// A speech model the user can download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceModel {
    /// Stable identifier, also the name of the model's folder.
    pub id: &'static str,
    pub display_name: &'static str,
    pub family: ModelFamily,
    pub languages: LanguageSupport,
    pub files: &'static [ModelFile],
    /// The licence in one line, shown next to the download button.
    pub licence_note: &'static str,
    /// One plain sentence about what the model is good for.
    pub plain_note: &'static str,
}

impl VoiceModel {
    /// The whole download, in bytes.
    pub fn total_download_bytes(&self) -> u64 {
        self.files.iter().map(|file| file.approximate_bytes).sum()
    }
}

const WHISPER_REPOSITORY: &str = "ggerganov/whisper.cpp";
const PARAKEET_REPOSITORY: &str = "istupakov/parakeet-tdt-0.6b-v3-onnx";

static CATALOG: [VoiceModel; 3] = [
    VoiceModel {
        id: "whisper-base",
        display_name: "Whisper Base",
        family: ModelFamily::Whisper,
        languages: LanguageSupport::Multilingual,
        files: &[ModelFile {
            repository: WHISPER_REPOSITORY,
            remote_path: "ggml-base-q5_1.bin",
            local_name: "ggml-base-q5_1.bin",
            approximate_bytes: 59_700_000,
        }],
        licence_note: "MIT",
        plain_note: "Small and quick. Understands about 99 languages. A good first choice.",
    },
    VoiceModel {
        id: "whisper-small",
        display_name: "Whisper Small",
        family: ModelFamily::Whisper,
        languages: LanguageSupport::Multilingual,
        files: &[ModelFile {
            repository: WHISPER_REPOSITORY,
            remote_path: "ggml-small-q5_1.bin",
            local_name: "ggml-small-q5_1.bin",
            approximate_bytes: 190_100_000,
        }],
        licence_note: "MIT",
        plain_note: "More accurate than Base, a little slower. Understands about 99 languages.",
    },
    VoiceModel {
        id: "parakeet-v3",
        display_name: "Parakeet v3",
        family: ModelFamily::Parakeet,
        languages: LanguageSupport::European25,
        files: &[
            ModelFile {
                repository: PARAKEET_REPOSITORY,
                remote_path: "encoder-model.int8.onnx",
                local_name: "encoder-model.int8.onnx",
                approximate_bytes: 636_400_000,
            },
            ModelFile {
                repository: PARAKEET_REPOSITORY,
                remote_path: "decoder_joint-model.int8.onnx",
                local_name: "decoder_joint-model.int8.onnx",
                approximate_bytes: 30_000_000,
            },
            ModelFile {
                repository: PARAKEET_REPOSITORY,
                remote_path: "nemo128.onnx",
                local_name: "nemo128.onnx",
                approximate_bytes: 140_000,
            },
            ModelFile {
                repository: PARAKEET_REPOSITORY,
                remote_path: "vocab.txt",
                local_name: "vocab.txt",
                approximate_bytes: 94_000,
            },
        ],
        licence_note: "CC-BY-4.0, by NVIDIA (attribution required)",
        plain_note: "Very accurate for 25 European languages. A large download that needs a fast computer.",
    },
];

/// All models the user can choose from, in the order they are shown.
pub fn catalog() -> &'static [VoiceModel] {
    &CATALOG
}

/// Looks a model up by its identifier.
pub fn find_model(id: &str) -> Option<&'static VoiceModel> {
    CATALOG.iter().find(|model| model.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_ids_are_unique() {
        let ids: HashSet<_> = catalog().iter().map(|model| model.id).collect();
        assert_eq!(ids.len(), catalog().len());
    }

    #[test]
    fn every_model_lists_at_least_one_file_and_a_licence_note() {
        for model in catalog() {
            assert!(!model.files.is_empty(), "{} has no files", model.id);
            assert!(
                !model.licence_note.is_empty(),
                "{} has no licence",
                model.id
            );
            assert!(!model.plain_note.is_empty(), "{} has no note", model.id);
        }
    }

    #[test]
    fn the_total_download_size_of_parakeet_is_about_667_megabytes() {
        let parakeet = find_model("parakeet-v3").unwrap();
        let megabytes = parakeet.total_download_bytes() / 1_000_000;
        assert!((660..=670).contains(&megabytes), "got {megabytes} MB");
    }

    #[test]
    fn unknown_models_are_not_found() {
        assert!(find_model("moonshine-base").is_none());
        assert!(find_model("../escape").is_none());
    }

    #[test]
    fn local_names_are_plain_file_names_that_cannot_leave_the_model_folder() {
        for model in catalog() {
            for file in model.files {
                assert!(
                    !file.local_name.contains(['/', '\\']) && file.local_name != "..",
                    "{} has an unsafe local name",
                    model.id
                );
            }
        }
    }
}
