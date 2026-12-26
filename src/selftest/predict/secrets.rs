//! The part of the `edit-prediction` scenario on the secrets check: a request with a secret in it does not go out and
//! pauses its file, and without gitleaks nothing goes out until the user chooses to send unchecked.

use super::*;
use crate::selftest::helpers::editors;

/// A token of the shape gitleaks' rule `github-pat` finds, put together here so that this file holds none.
pub(super) fn token() -> String {
    format!("ghp_{}{}", "Xk7Pq2Lm9Rt4Vw1Zb8", "Nc5Hd3Jf6Gs0Ya2Ue7")
}

/// Times the secrets check of the big file twice on a worker thread, then asks about a file with a secret through a
/// provider outside the Mac.
pub(super) fn run() {
    let Some(big) = open("big.rs") else {
        return give_up(SCENARIO, "the big file opens");
    };
    let text = text(&big);
    let scan = predict::provider::gitleaks();
    let spawned = std::thread::Builder::new()
        .name("selftest-gitleaks".into())
        .spawn(move || {
            let mut times = Vec::new();
            let mut verdicts = Vec::new();
            for _ in 0..2 {
                let started = std::time::Instant::now();
                verdicts.push(scan(&text));
                times.push(started.elapsed());
            }
            crate::util::main_soon(move || secrets_timed(&times, &verdicts));
        });
    if spawned.is_err() {
        give_up(SCENARIO, "the secrets check starts");
    }
}

fn secrets_timed(times: &[Duration], verdicts: &[predict::guard::Verdict]) {
    let missing = verdicts.contains(&predict::guard::Verdict::NotInstalled);
    check(
        "the secrets check of a 10 000-line file runs once per revision, off the main thread",
        missing || verdicts.iter().all(|v| *v == predict::guard::Verdict::Clean),
        format!("{verdicts:?} in {times:?}"),
    );
    let Some(view) = open("src/secret.rs") else {
        return give_up(SCENARIO, "the file with a secret opens");
    };
    let end = after_text(&view, "\"\n");
    caret_at_byte(&view, end);
    let stub = Arc::new(Stub::new(vec![Ok(vec![]), Ok(vec![])], Duration::from_millis(10)));
    if let Ok(mut current) = STUB.lock() {
        *current = Some(stub.clone());
    }
    predict_probe::force_outside(&editors(), stub);
    ask(&view);
    if missing {
        when(status_says_gitleaks, secrets_held);
    } else {
        when(|view| status_says_secret(view, true), secret_found);
    }
}

/// Without gitleaks nothing goes out and the status bar says why, until the user chooses to send unchecked.
fn secrets_held() {
    let Some(view) = open("src/secret.rs") else {
        return give_up(SCENARIO, "src/secret.rs opens in an editor");
    };
    let status = predict_probe::status_shown(&view);
    check(
        "skipped: gitleaks missing; nothing goes out and the status bar says why",
        counts().0 == 0
            && status
                .as_ref()
                .is_some_and(|(title, on)| title.contains("gitleaks") && *on),
        format!("{status:?}"),
    );
    predict::provider::set_unchecked(&editors(), true);
    ask(&view);
    when(|view| counts().0 >= 1 && status_says_gitleaks(view), secrets_unchecked);
}

/// Once the user chose to send unchecked, the text goes out and the status bar says so once.
fn secrets_unchecked() {
    let Some(view) = open("src/secret.rs") else {
        return give_up(SCENARIO, "src/secret.rs opens in an editor");
    };
    check(
        "skipped: gitleaks missing; sent unchecked once the user chose so, and the status bar says so",
        counts().0 == 1 && predict_probe::status_shown(&view).is_some_and(|(title, _)| title.contains("gitleaks")),
        format!("{:?}", predict_probe::status_shown(&view)),
    );
    predict::provider::set_unchecked(&editors(), false);
    predict_probe::force(&editors(), None);
    budget();
}

fn status_says_gitleaks(view: &EditorTextView) -> bool {
    predict_probe::status_shown(view).is_some_and(|(title, _)| title.contains("gitleaks"))
}

fn secret_found() {
    let Some(view) = open("src/secret.rs") else {
        return give_up(SCENARIO, "src/secret.rs opens in an editor");
    };
    let status = predict_probe::status_shown(&view);
    check(
        "a request for a provider outside the Mac with a secret in it sends nothing and pauses the file",
        counts().0 == 0
            && status
                .as_ref()
                .is_some_and(|(title, on)| title.contains("Secret") && !on),
        format!("{status:?}"),
    );
    picture(&view, "predict-secret");
    let token = token();
    let start = text(&view).find(&token).unwrap_or(0);
    let from = view.document().text().byte_to_utf16(start).unwrap_or(0);
    view.setSelectedRange(NSRange::new(from, token.len()));
    ide_ui_editor::probe::type_text(&view, "none");
    let end = after_text(&view, "\"\n");
    caret_at_byte(&view, end);
    ask(&view);
    // The pause shows in the status of the file with the secret, not in that of `main.rs`, which `when` watches.
    helpers::wait_until(
        || open("src/secret.rs").is_some_and(|view| counts().0 >= 1 && status_says_secret(&view, false)),
        |_| secret_gone(),
    );
}

fn secret_gone() {
    let Some(view) = open("src/secret.rs") else {
        return give_up(SCENARIO, "src/secret.rs opens in an editor");
    };
    let status = predict_probe::status_shown(&view);
    check(
        "once a later revision checks clean, the request goes out and the pause ends",
        counts().0 == 1 && status.as_ref().is_some_and(|(title, _)| !title.contains("Secret")),
        format!("{status:?}"),
    );
    predict_probe::force(&editors(), None);
    budget();
}

fn status_says_secret(view: &EditorTextView, says: bool) -> bool {
    predict_probe::status_shown(view).is_some_and(|(title, _)| title.contains("Secret") == says)
}
