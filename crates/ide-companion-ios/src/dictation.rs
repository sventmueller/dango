//! Dictation's request to OpenAI's transcription (E247): the recording as a WAV file in a multipart form, and the
//! text or the reason from the answer.

use serde_json::Value;

/// The transcription model; it knows technical words and mixed German and English better than the iPhone's own.
pub(crate) const MODEL: &str = "gpt-4o-mini-transcribe";

/// Tells the model what it hears, so file names and programming words come out as written.
const PROMPT: &str = "A prompt to a coding agent, often with English technical terms, file and function names.";

/// `pcm` as a 16-bit mono WAV file at `rate` samples per second.
pub(crate) fn wav(pcm: &[i16], rate: u32) -> Vec<u8> {
    let data = u32::try_from(pcm.len() * 2).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(44 + pcm.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for sample in pcm {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// The language code the transcription takes for the app's `language`.
pub(crate) fn iso(language: &str) -> String {
    language.split(['-', '_']).next().unwrap_or("en").to_lowercase()
}

/// The form `/v1/audio/transcriptions` takes, with the WAV file `audio` spoken in `language` (`de`, `pt-BR`), split
/// by `boundary`.
pub(crate) fn form(boundary: &str, audio: &[u8], language: &str) -> Vec<u8> {
    let iso = iso(language);
    let mut out = Vec::with_capacity(audio.len() + 512);
    for (name, value) in [
        ("model", MODEL),
        ("prompt", PROMPT),
        ("language", &iso),
        ("response_format", "json"),
    ] {
        out.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes(),
        );
    }
    out.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"dictation.wav\"\r\n\
             Content-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    out.extend_from_slice(audio);
    out.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    out
}

/// The text of an answer with HTTP status `status`, or why there is none.
pub(crate) fn text_of(status: i64, body: &[u8]) -> Result<String, String> {
    if status == 200 {
        let json: Value =
            serde_json::from_slice(body).map_err(|why| format!("OpenAI's answer cannot be read: {why}"))?;
        return json["text"]
            .as_str()
            .map(|t| t.trim().to_string())
            .ok_or_else(|| "OpenAI sent no text".to_string());
    }
    // A proxy on the way may answer with a page of its own; the status then says what failed.
    let message = serde_json::from_slice(body).map_or_else(
        |_| String::new(),
        |json: Value| json["error"]["message"].as_str().unwrap_or("").trim().to_owned(),
    );
    Err(if message.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {message}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_becomes_a_wav_file_that_says_its_rate_and_length() {
        let file = wav(&[1, -1, 256], 24_000);
        assert_eq!(file.len(), 44 + 6);
        assert_eq!(&file[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(file[4..8].try_into().unwrap()), 36 + 6);
        assert_eq!(u32::from_le_bytes(file[24..28].try_into().unwrap()), 24_000);
        assert_eq!(u32::from_le_bytes(file[40..44].try_into().unwrap()), 6);
        assert_eq!(&file[44..], &[1, 0, 0xff, 0xff, 0, 1]);
    }

    #[test]
    fn the_form_carries_the_model_and_the_file_between_boundaries() {
        let body = String::from_utf8(form("XB", b"WAVE", "pt-BR")).unwrap();
        assert!(
            body.starts_with(
                "--XB\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\ngpt-4o-mini-transcribe\r\n"
            )
        );
        assert!(body.contains("name=\"language\"\r\n\r\npt\r\n"));
        assert!(body.contains("filename=\"dictation.wav\"\r\nContent-Type: audio/wav\r\n\r\nWAVE\r\n--XB--\r\n"));
    }

    #[test]
    fn an_answer_gives_its_text_or_openais_reason() {
        assert_eq!(
            text_of(200, br#"{"text":" Lies die README. "}"#),
            Ok("Lies die README.".into())
        );
        assert_eq!(
            text_of(401, br#"{"error":{"message":"Incorrect API key"}}"#),
            Err("HTTP 401: Incorrect API key".into())
        );
        assert_eq!(text_of(502, b"<html>"), Err("HTTP 502".into()));
        assert!(text_of(200, b"<html>").is_err_and(|why| why.starts_with("OpenAI's answer cannot be read")));
        assert_eq!(text_of(200, b"{}"), Err("OpenAI sent no text".into()));
    }
}
