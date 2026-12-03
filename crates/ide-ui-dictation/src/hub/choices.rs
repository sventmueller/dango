//! The dictation choices as an app's settings keep them: mode, models, language, post-processing, microphone and
//! vocabulary, which lowspeak's pipeline takes from the app's `Host` at the start of each dictation.

use lowspeak::config::settings::{ChosenMicrophone, Settings as Engine};
use lowspeak::config::vocabulary;
use lowspeak::dictation::Choices;
use lowspeak::models::{Language, LocalModel, OnlineModel, PostProcessingMode, TranscriptionMode};
use serde::{Deserialize, Serialize};

/// The choices under lowspeak's stored names, so a name a later lowspeak drops falls back to its default instead of
/// making the whole entry unreadable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stored {
    /// `online` or `local`.
    pub mode: String,
    /// The local Whisper or Parakeet model.
    pub local_model: String,
    /// The online model of OpenAI or Groq.
    pub online_model: String,
    /// The spoken language, `auto` to detect it.
    pub language: String,
    /// What a language model does with the text afterwards.
    pub post_processing: String,
    /// The chosen input device; `None` for the system's default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microphone: Option<Microphone>,
    /// Words the transcription spells as written here.
    pub vocabulary: Vec<String>,
}

/// A chosen input device: CoreAudio's UID and the name shown while it is not connected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Microphone {
    /// CoreAudio's UID.
    pub id: String,
    /// The device's name.
    pub name: String,
}

impl Default for Stored {
    fn default() -> Stored {
        Stored::from(&defaults())
    }
}

/// Lowspeak's defaults, which are the app's until the user chooses.
pub fn defaults() -> Choices {
    Choices {
        settings: Engine {
            mode: TranscriptionMode::Online,
            local_model: LocalModel::LargeV3Turbo,
            online_model: OnlineModel::GptTranscribe,
            language: Language::Auto,
            post_processing: PostProcessingMode::Off,
            preprocessing: true,
            start_sound: false,
        },
        microphone: None,
        vocabulary: Vec::new(),
    }
}

impl From<&Choices> for Stored {
    fn from(choices: &Choices) -> Stored {
        let settings = &choices.settings;
        Stored {
            mode: settings.mode.raw_value().into(),
            local_model: settings.local_model.raw_value().into(),
            online_model: settings.online_model.raw_value().into(),
            language: settings.language.raw_value().into(),
            post_processing: settings.post_processing.raw_value().into(),
            microphone: choices.microphone.as_ref().map(|m| Microphone {
                id: m.id.clone(),
                name: m.name.clone(),
            }),
            vocabulary: choices.vocabulary.clone(),
        }
    }
}

impl From<&Stored> for Choices {
    fn from(stored: &Stored) -> Choices {
        let base = defaults().settings;
        Choices {
            settings: Engine {
                mode: TranscriptionMode::from_raw(&stored.mode).unwrap_or(base.mode),
                local_model: LocalModel::from_raw(&stored.local_model).unwrap_or(base.local_model),
                online_model: OnlineModel::from_raw(&stored.online_model).unwrap_or(base.online_model),
                language: Language::from_raw(&stored.language).unwrap_or(base.language),
                post_processing: PostProcessingMode::from_raw(&stored.post_processing).unwrap_or(base.post_processing),
                ..base
            },
            microphone: stored
                .microphone
                .as_ref()
                .filter(|m| !m.id.is_empty())
                .map(|m| ChosenMicrophone {
                    id: m.id.clone(),
                    name: m.name.clone(),
                }),
            vocabulary: vocabulary::parse(&stored.vocabulary.join(",")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lowspeaks() -> Choices {
        let mut choices = defaults();
        choices.settings.mode = TranscriptionMode::Local;
        choices.settings.local_model = LocalModel::ParakeetUltra;
        choices.settings.language = Language::De;
        choices.microphone = Some(ChosenMicrophone {
            id: "coreaudio:AirPods".into(),
            name: "AirPods".into(),
        });
        choices.vocabulary = vec!["Postgres".into(), "Traefik".into()];
        choices
    }

    #[test]
    fn nothing_stored_gives_lowspeaks_defaults_and_what_is_stored_comes_back() {
        assert_eq!(Choices::from(&Stored::default()), defaults());
        assert_eq!(Choices::from(&Stored::from(&lowspeaks())), lowspeaks());
    }

    #[test]
    fn an_unknown_or_empty_name_falls_back_alone_and_the_vocabulary_is_cleaned() {
        let choices = Choices::from(&Stored {
            mode: "local".into(),
            local_model: "telepathy".into(),
            online_model: String::new(),
            language: "de".into(),
            post_processing: String::new(),
            microphone: Some(Microphone {
                id: String::new(),
                name: "Headset".into(),
            }),
            vocabulary: vec!["Postgres".into(), "postgres".into(), "<x>".into()],
        });
        assert_eq!(choices.settings.mode, TranscriptionMode::Local);
        assert_eq!(choices.settings.local_model, LocalModel::LargeV3Turbo);
        assert_eq!(choices.settings.online_model, defaults().settings.online_model);
        assert_eq!(choices.settings.language, Language::De);
        assert_eq!(choices.settings.post_processing, defaults().settings.post_processing);
        assert_eq!(choices.microphone, None);
        assert_eq!(choices.vocabulary, ["Postgres", "x"]);
    }
}
