//! Commands on their way to a Mac: their ids, the files the direct way carries in them, and the last ones as the
//! presence record repeats them.

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::io;
use std::path::PathBuf;

use ide_companion::{Action, Command};

/// The id of a command sent at `sent`, no other command's even at the same moment.
pub(crate) fn command_id(sent: f64) -> String {
    format!(
        "{:016x}-{:016x}",
        sent.to_bits(),
        RandomState::new().hash_one(sent.to_bits())
    )
}

/// `command` with the files of `assets` in the images that name their fields, as the direct way carries them.
pub(crate) fn carried(command: &Command, assets: &[(String, PathBuf)]) -> io::Result<Command> {
    use base64::Engine;
    let mut carried = command.clone();
    for image in carried.action.images_mut() {
        if let Some((_, path)) = assets.iter().find(|(field, _)| *field == image.field) {
            let bytes = std::fs::read(path)?;
            image.data = Some(base64::engine::general_purpose::STANDARD.encode(bytes));
        }
    }
    Ok(carried)
}

/// Adds `command` to the commands `recent`, sent last, which the presence record carries: a request that loses the race
/// for the record to another sent at the same time still leaves its command in the one that wins.
pub(crate) fn remember(recent: &mut Vec<Command>, command: &Command) {
    recent.retain(|kept| command.sent - kept.sent <= ide_companion::HINT_KEEP_MS);
    if matches!(command.action, Action::Watch { .. }) {
        recent.retain(|kept| !matches!(kept.action, Action::Watch { .. }));
    }
    recent.push(command.clone());
    let excess = recent.len().saturating_sub(ide_companion::HINT_KEEP);
    recent.drain(..excess);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_companion::{HINT_KEEP, HINT_KEEP_MS, Image};

    fn stop(id: usize, sent: f64) -> Command {
        Command {
            id: id.to_string(),
            sent,
            action: Action::Stop { session: "s".into() },
            spoken: false,
        }
    }

    fn watch(id: usize, sent: f64) -> Command {
        Command {
            action: Action::Watch { sessions: Vec::new() },
            ..stop(id, sent)
        }
    }

    fn ids(commands: &[Command]) -> Vec<&str> {
        commands.iter().map(|command| command.id.as_str()).collect()
    }

    #[test]
    fn two_commands_of_one_moment_differ() {
        assert_ne!(command_id(5.0), command_id(5.0));
    }

    #[test]
    fn a_command_overtaken_by_the_next_is_still_there_and_an_old_one_is_not() {
        let mut recent = Vec::new();
        remember(&mut recent, &stop(1, 0.0));
        remember(&mut recent, &stop(2, 1.0));
        assert_eq!(ids(&recent), ["1", "2"]);
        remember(&mut recent, &stop(3, HINT_KEEP_MS + 0.5));
        assert_eq!(ids(&recent), ["2", "3"]);
        for id in 0..2 * HINT_KEEP {
            remember(&mut recent, &stop(id, HINT_KEEP_MS + 1.0));
        }
        assert_eq!(recent.len(), HINT_KEEP);
        assert_eq!(
            recent.last().map(|last| last.id.clone()),
            Some((2 * HINT_KEEP - 1).to_string())
        );
    }

    #[test]
    fn only_the_last_word_on_the_open_threads_counts() {
        let mut recent = Vec::new();
        remember(&mut recent, &watch(1, 0.0));
        remember(&mut recent, &stop(2, 0.0));
        remember(&mut recent, &watch(3, 0.0));
        assert_eq!(ids(&recent), ["2", "3"]);
    }

    #[test]
    fn a_prompt_goes_directly_with_its_images_or_not_at_all() {
        let file = std::env::temp_dir().join(format!("carried-{}", std::process::id()));
        std::fs::write(&file, b"abc").expect("the temporary folder takes files");
        let prompt = Command {
            action: Action::Prompt {
                session: "s".into(),
                text: "look".into(),
                images: vec![Image {
                    name: None,
                    media_type: "image/jpeg".into(),
                    field: "image0".into(),
                    data: None,
                }],
            },
            ..stop(1, 0.0)
        };
        let assets = [("image0".to_owned(), file.clone())];
        let carried = |assets: &[(String, PathBuf)]| {
            super::carried(&prompt, assets).map(|mut command| {
                command
                    .action
                    .images_mut()
                    .iter()
                    .map(|image| image.data.clone())
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(carried(&assets).ok(), Some(vec![Some("YWJj".to_owned())]));
        assert_eq!(carried(&[]).ok(), Some(vec![None]));
        std::fs::remove_file(&file).expect("it was written");
        assert!(carried(&assets).is_err(), "a prompt without its picture would mislead");
    }
}
