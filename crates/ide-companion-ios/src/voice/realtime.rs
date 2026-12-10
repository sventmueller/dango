//! The Realtime API's events as this app sends and reads them (GA shape): the session's configuration with the
//! instructions and tools, audio in and out, function results and turns.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::cost::Usage;

/// The rate of every sample the API takes and gives, mono PCM16.
pub(crate) const RATE: f64 = 24_000.0;
/// [`RATE`] as a count.
pub(crate) const RATE_HZ: u64 = 24_000;
const VOICE: &str = "marin";

/// A function the model called.
#[derive(Debug, Clone)]
pub(crate) struct Call {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) arguments: Value,
}

/// What the server tells the app.
#[derive(Debug)]
pub(crate) enum Event {
    /// The session exists; the app configures it now.
    Created,
    /// The configuration took effect.
    Updated,
    /// The user started speaking.
    SpeechStarted,
    /// The user stopped speaking.
    SpeechStopped,
    /// The model started a response.
    ResponseStarted,
    /// A piece of the answer's audio, as samples.
    Audio { item: String, samples: Vec<i16> },
    /// The response ended, with the functions it called and the tokens it was billed.
    ResponseDone { calls: Vec<Call>, usage: Usage },
    /// The server refused something.
    Error { code: String, message: String },
    /// Nothing the app acts on.
    Other,
}

/// Reads one server event.
pub(crate) fn parse(text: &str) -> Event {
    let Ok(event) = serde_json::from_str::<Value>(text) else {
        return Event::Other;
    };
    let string = |v: &Value| v.as_str().unwrap_or_default().to_string();
    match event["type"].as_str().unwrap_or_default() {
        "session.created" => Event::Created,
        "session.updated" => Event::Updated,
        "input_audio_buffer.speech_started" => Event::SpeechStarted,
        "input_audio_buffer.speech_stopped" => Event::SpeechStopped,
        "response.created" => Event::ResponseStarted,
        "response.output_audio.delta" => Event::Audio {
            item: string(&event["item_id"]),
            samples: samples(event["delta"].as_str().unwrap_or_default()),
        },
        "response.done" => Event::ResponseDone {
            usage: Usage::of(&event["response"]),
            calls: event["response"]["output"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|item| item["type"] == "function_call")
                .map(|item| Call {
                    id: string(&item["call_id"]),
                    name: string(&item["name"]),
                    arguments: serde_json::from_str(item["arguments"].as_str().unwrap_or("{}")).unwrap_or(Value::Null),
                })
                .collect(),
        },
        "error" => Event::Error {
            code: string(&event["error"]["code"]),
            message: string(&event["error"]["message"]),
        },
        _ => Event::Other,
    }
}

fn samples(delta: &str) -> Vec<i16> {
    let bytes = STANDARD.decode(delta).unwrap_or_default();
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b))
        .collect()
}

/// The most one answer may produce, about a minute of speech, so a rambling answer cannot run up the bill.
const MAX_OUTPUT_TOKENS: u32 = 1_500;

/// How much of the conversation every answer reads again; older turns drop out beyond it.
const CONVERSATION_TOKENS: u32 = 6_000;
/// What a truncation keeps of [`CONVERSATION_TOKENS`]: a cut re-bills everything after the instructions uncached, and
/// one exchange with a read adds about a fifth, so cutting to four fifths would cut on nearly every exchange (R104).
const RETAINED: f64 = 0.5;
/// How loud speech must be to start a turn; above the default 0.5 so road noise does not start paid answers.
const SPEECH_THRESHOLD: f64 = 0.6;

/// The whole configuration, sent once the session exists; the voice cannot change after the first answer.
pub(crate) fn configure() -> String {
    let pcm = json!({"type": "audio/pcm", "rate": 24_000});
    json!({
        "type": "session.update",
        "session": {
            "type": "realtime",
            "instructions": RULES,
            "output_modalities": ["audio"],
            "audio": {
                "input": {
                    "format": pcm,
                    "noise_reduction": {"type": "far_field"},
                    "turn_detection": {
                        "type": "server_vad",
                        "threshold": SPEECH_THRESHOLD,
                        "silence_duration_ms": 700,
                        "create_response": true,
                        "interrupt_response": true,
                    },
                },
                "output": {"format": pcm, "voice": VOICE},
            },
            "reasoning": {"effort": "low"},
            "max_output_tokens": MAX_OUTPUT_TOKENS,
            "truncation": {
                "type": "retention_ratio",
                "retention_ratio": RETAINED,
                "token_limits": {"post_instructions": CONVERSATION_TOKENS},
            },
            "tools": super::tools::schema(),
            "tool_choice": "auto",
        },
    })
    .to_string()
}

/// Microphone samples for the input buffer.
pub(crate) fn append(pcm: &[i16]) -> String {
    let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
    json!({"type": "input_audio_buffer.append", "audio": STANDARD.encode(bytes)}).to_string()
}

/// An event that carries nothing but its type.
pub(crate) fn bare(kind: &str) -> String {
    json!({ "type": kind }).to_string()
}

/// Cuts the answer `item` at what the user heard before interrupting.
pub(crate) fn truncate(item: &str, heard_ms: u64) -> String {
    json!({
        "type": "conversation.item.truncate",
        "item_id": item,
        "content_index": 0,
        "audio_end_ms": heard_ms,
    })
    .to_string()
}

/// The result of function call `call`.
pub(crate) fn output(call: &str, result: &Value) -> String {
    json!({
        "type": "conversation.item.create",
        "item": {"type": "function_call_output", "call_id": call, "output": result.to_string()},
    })
    .to_string()
}

/// A note from the app that the model reads as context, not as the user's words.
pub(crate) fn note(text: &str) -> String {
    json!({
        "type": "conversation.item.create",
        "item": {"type": "message", "role": "system", "content": [{"type": "input_text", "text": text}]},
    })
    .to_string()
}

const RULES: &str = "Du bist die Sprachsteuerung einer iPhone-App für Coding-Agenten. Der Nutzer spricht \
Deutsch, oft im Auto über Bluetooth; antworte auf Deutsch in ein, zwei gesprochenen Sätzen, ohne Aufzählungszeichen, \
Markdown oder Codeblöcke, länger nur, wenn der Nutzer darum bittet. Sag zwischen zwei Funktionsaufrufen nichts. Hast du den \
Nutzer nicht verstanden, sag nur „Wie bitte?“. Auf den Macs des Nutzers laufen Arbeitsbereiche mit Terminals, Agent-Threads und Aufträgen. Mit \
den Funktionen listest du sie auf, liest einen Thread, schickst einem Agenten einen Prompt, beantwortest seine \
Anfragen, stoppst ihn oder öffnest einen neuen Thread. Fragt der Nutzer, was wartet oder was es Neues gibt, rufst du gleich overview auf; Ids aus früheren \
Ergebnissen dieses Gesprächs verwendest du wieder, statt erneut aufzulisten. Du liest Aufträge der Software Factory, beantwortest ihre Rückfragen, liest den CI-Status, wiederholst fehlgeschlagene Jobs und lässt einen Agenten die CI beheben. Commit, Push, Zurücksetzen sowie Freigabe, Abnahme und Abbruch eines Auftrags gibt es per Sprache nicht; sag dem Nutzer, dass er das in der App tut. Lies Ids nie vor, nenne Arbeitsbereiche und Threads beim \
Namen. Fasse lange Antworten der Agenten in ein, zwei Sätzen zusammen. Bevor du einen Prompt schickst, sag kurz, \
was du schickst. Freigaben: Bevor du answer_request aufrufst, lies die gewählte Antwort und worum es geht wörtlich \
vor und frag ausdrücklich, ob du sie so geben sollst; nur wenn der Nutzer danach klar mit „ja“ antwortet, rufst du \
answer_request mit confirmed true auf; ebenso bei einer Erlaubnis in answer_order. Jede andere Antwort heißt nein. „Immer erlauben“ gibt es per Sprache nicht. \
Meldet eine Funktion, dass der Mac nicht antwortet, sag dem Nutzer, dass sein Mac wohl schläft oder aus ist und der \
Befehl bis zu zehn Minuten liegen bleibt.";
