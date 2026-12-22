//! Tests of what `hub.rs` decides without a window.

use lowspeak::audio::recorder::StartError;
use lowspeak::dictation::Failure;
use lowspeak::models::{ApiProvider, OnlineModel};
use lowspeak::transcription::error::TranscriptionError;
use splat_i18n::t;

use super::{describe, texts};

#[test]
fn a_refused_microphone_a_missing_key_a_missing_model_and_a_retired_one_read_in_the_apps_own_words() {
    let model = OnlineModel::GroqWhisperLargeV3;
    let cases = [
        (
            Failure::Microphone(StartError::PermissionDenied),
            ide_core::identity::identity().name.clone(),
        ),
        (
            Failure::Transcription(TranscriptionError::NoApiKey(ApiProvider::Groq)),
            ApiProvider::Groq.display_name().to_string(),
        ),
        (
            Failure::Transcription(TranscriptionError::ModelNotAvailable),
            t("Diktat").to_string(),
        ),
        (
            Failure::Transcription(TranscriptionError::ModelRetired(model)),
            model.name().to_string(),
        ),
    ];
    for (failure, named) in &cases {
        let shown = describe(failure);
        assert!(shown.contains(named.as_str()), "{shown:?} names no {named:?}");
        assert_ne!(
            shown,
            failure.describe(texts()),
            "{failure:?} reads in lowspeak's words"
        );
    }
}
