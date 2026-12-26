//! Dictation for one thread's prompt (E247): the microphone records while the button is held, and OpenAI's
//! transcription turns the recording into text for the input field.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSMutableURLRequest, NSString, NSURL, NSURLResponse, NSURLSession,
};
use splat_i18n::t;

use super::audio::{self, Audio, Change};
use crate::dictation;
use crate::speech::dictating::MOST_SAMPLES;
use crate::speech::realtime::RATE_HZ;

/// The microphone while the button is held.
pub(crate) struct Recording {
    audio: Audio,
    samples: Arc<Mutex<Vec<i16>>>,
    since: Instant,
}

impl Recording {
    /// Opens the microphone; the user was asked for it before. `full` runs once, on the audio's thread, when the
    /// recording reached its longest.
    pub(crate) fn start(full: impl Fn() + Send + Sync + 'static) -> Result<Recording, String> {
        audio::activate_for_dictation()?;
        let samples = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&samples);
        let told = AtomicBool::new(false);
        let started = Audio::start(
            Arc::new(move |chunk: Vec<i16>| {
                let Ok(mut all) = sink.lock() else { return };
                if all.len() < MOST_SAMPLES {
                    all.extend_from_slice(&chunk);
                } else if !told.swap(true, Ordering::Relaxed) {
                    drop(all);
                    full();
                }
            }),
            Arc::new(|| {}),
            false,
        );
        match started {
            Ok(audio) => Ok(Recording {
                audio,
                samples,
                since: Instant::now(),
            }),
            Err(why) => {
                audio::deactivate();
                Err(why)
            }
        }
    }

    pub(crate) fn is_full(&self) -> bool {
        self.samples.lock().is_ok_and(|samples| samples.len() >= MOST_SAMPLES)
    }

    /// Calls `f` on the main thread when a call takes the microphone or its route changes.
    pub(crate) fn observe(&self, f: impl Fn(Change) + 'static) {
        self.audio.observe(f);
    }

    /// Records on where the engine stopped for a new route; whether the microphone is open.
    pub(crate) fn go_on(&self) -> bool {
        if self.audio.running() {
            return true;
        }
        match self.audio.restart() {
            Ok(()) => true,
            Err(why) => {
                crate::diag::failed("recording on after a new route", &why);
                false
            }
        }
    }

    /// Closes the microphone; gives how long it was open and what it heard.
    pub(crate) fn finish(self) -> (Duration, Vec<i16>) {
        self.audio.stop();
        audio::deactivate();
        let mut samples = self.samples.lock().unwrap_or_else(PoisonError::into_inner);
        (self.since.elapsed(), std::mem::take(&mut *samples))
    }
}

/// Sends `pcm` to OpenAI with key `key`; `done` gets the text or why there is none, on some thread.
pub(crate) fn transcribe(key: &str, pcm: &[i16], done: impl FnOnce(Result<String, String>) + Send + 'static) {
    let Some(url) = NSURL::URLWithString(&NSString::from_str("https://api.openai.com/v1/audio/transcriptions")) else {
        done(Err(t("Keine Verbindung zu OpenAI").to_string()));
        return;
    };
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let boundary = format!("boundary-{nanos:x}");
    let body = dictation::form(
        &boundary,
        &dictation::wav(pcm, u32::try_from(RATE_HZ).unwrap_or(u32::MAX)),
        &crate::appearance::language(),
    );
    let request = NSMutableURLRequest::requestWithURL(&url);
    request.setHTTPMethod(&NSString::from_str("POST"));
    request.setValue_forHTTPHeaderField(
        Some(&NSString::from_str(&format!("Bearer {key}"))),
        &NSString::from_str("Authorization"),
    );
    request.setValue_forHTTPHeaderField(
        Some(&NSString::from_str(&format!(
            "multipart/form-data; boundary={boundary}"
        ))),
        &NSString::from_str("Content-Type"),
    );
    request.setHTTPBody(Some(&NSData::from_vec(body)));
    let done = Mutex::new(Some(done));
    let block = RcBlock::new(
        move |data: *mut NSData, response: *mut NSURLResponse, error: *mut NSError| {
            let Some(done) = done.lock().ok().and_then(|mut d| d.take()) else {
                return;
            };
            // SAFETY: NSURLSession hands valid objects or null, alive for the call.
            let (data, response, error) = unsafe { (data.as_ref(), response.as_ref(), error.as_ref()) };
            if let Some(error) = error {
                done(Err(error.localizedDescription().to_string()));
                return;
            }
            let status = response
                .and_then(|r| r.downcast_ref::<NSHTTPURLResponse>())
                .map_or(0, |r| r.statusCode() as i64);
            let body = data.map(NSData::to_vec).unwrap_or_default();
            done(dictation::text_of(status, &body));
        },
    );
    // SAFETY: the block only touches `Send` state, as the session's queue requires.
    let task = unsafe { NSURLSession::sharedSession().dataTaskWithRequest_completionHandler(&request, &block) };
    task.resume();
}
