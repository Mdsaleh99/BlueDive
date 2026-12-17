//! Spotting the wake word and the stop phrases in a transcript.
//!
//! Hands-free mode transcribes everything said near the microphone and keeps only what is meant
//! for BlueDive: a request that starts with the wake word, or a stop phrase. Everything else is
//! dropped the moment it is transcribed.
//!
//! Speech engines spell the same sounds differently ("BlueDive", "Blue dive", "blue-dive,"), so
//! matching ignores case, spaces and punctuation.

/// What a person might say to stop BlueDive, with punctuation and case removed.
const STOP_PHRASES: [&str; 3] = ["stop", "stop it", "cancel"];

/// Lower-case letters and digits only: "Blue-Dive," becomes "bluedive".
fn letters_and_digits(text: &str) -> String {
    text.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// If `transcript` starts with the wake word, returns the request that follows it.
///
/// Returns `None` when the wake word is absent, or when nothing follows it (saying only
/// "BlueDive" is not a request).
pub fn strip_wake_word(transcript: &str, wake_word: &str) -> Option<String> {
    let wanted = letters_and_digits(wake_word);
    if wanted.is_empty() {
        return None;
    }
    let words: Vec<&str> = transcript.split_whitespace().collect();
    let mut heard = String::new();
    for (position, word) in words.iter().enumerate() {
        heard.push_str(&letters_and_digits(word));
        if heard == wanted {
            let request = words[position + 1..].join(" ");
            let request =
                request.trim_start_matches(|character: char| !character.is_alphanumeric());
            return (!request.is_empty()).then(|| request.to_string());
        }
        // "Blue" then "dive" is still on the way to "bluedive"; "Hello" is not.
        if !wanted.starts_with(&heard) {
            return None;
        }
    }
    None
}

/// True for "stop", "stop it" and "cancel", with or without the wake word in front.
pub fn is_stop_phrase(transcript: &str, wake_word: &str) -> bool {
    let spoken = strip_wake_word(transcript, wake_word);
    let spoken = spoken.as_deref().unwrap_or(transcript);
    let normalized = spoken
        .split_whitespace()
        .map(letters_and_digits)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    STOP_PHRASES.contains(&normalized.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blue_dive_with_a_space_counts_as_the_wake_word() {
        assert_eq!(
            strip_wake_word("Blue dive open notepad", "BlueDive").as_deref(),
            Some("open notepad")
        );
        assert_eq!(
            strip_wake_word("bluedive open notepad", "BlueDive").as_deref(),
            Some("open notepad")
        );
    }

    #[test]
    fn a_transcript_without_the_wake_word_is_ignored() {
        assert_eq!(strip_wake_word("open notepad please", "BlueDive"), None);
        assert_eq!(strip_wake_word("blue sky dive", "BlueDive"), None);
        assert_eq!(strip_wake_word("", "BlueDive"), None);
    }

    #[test]
    fn the_wake_word_alone_gives_no_goal() {
        assert_eq!(strip_wake_word("BlueDive", "BlueDive"), None);
        assert_eq!(strip_wake_word("Blue dive.", "BlueDive"), None);
    }

    #[test]
    fn punctuation_after_the_wake_word_is_removed() {
        assert_eq!(
            strip_wake_word("BlueDive, open notepad", "BlueDive").as_deref(),
            Some("open notepad")
        );
        assert_eq!(
            strip_wake_word("Blue dive: - open notepad.", "BlueDive").as_deref(),
            Some("open notepad.")
        );
    }

    #[test]
    fn a_custom_wake_word_works_the_same_way() {
        assert_eq!(
            strip_wake_word("Hey Computer open notepad", "hey computer").as_deref(),
            Some("open notepad")
        );
    }

    #[test]
    fn a_blank_wake_word_matches_nothing() {
        assert_eq!(strip_wake_word("open notepad", "  "), None);
    }

    #[test]
    fn stop_phrases_work_without_the_wake_word() {
        assert!(is_stop_phrase("Stop.", "BlueDive"));
        assert!(is_stop_phrase("stop it", "BlueDive"));
        assert!(is_stop_phrase("Cancel!", "BlueDive"));
        assert!(is_stop_phrase("BlueDive, stop", "BlueDive"));
        assert!(is_stop_phrase("blue dive cancel", "BlueDive"));
    }

    #[test]
    fn other_sentences_are_not_stop_phrases() {
        assert!(!is_stop_phrase("please stop the music", "BlueDive"));
        assert!(!is_stop_phrase("open notepad", "BlueDive"));
        assert!(!is_stop_phrase("BlueDive", "BlueDive"));
    }
}
