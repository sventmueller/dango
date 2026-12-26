//! What the iPhone fetches from this Mac on demand (E248): each [`Want`] goes to the module that knows its kind.

use std::rc::Rc;

use ide_companion::Want;
use splat_i18n::t;

use crate::answer::{Answer, Off};
use crate::state::State;

pub(super) fn fetch(cx: &Rc<State>, prefix: &str, want: &Want, answer: Answer) {
    match want {
        #[cfg(feature = "checkpoints")]
        Want::Changes { session } => crate::changes::changes(cx, prefix, session, answer),
        #[cfg(feature = "checkpoints")]
        Want::CheckpointDiff {
            session,
            checkpoint,
            file,
        } => crate::changes::diff(cx, prefix, session, checkpoint, file, answer),
        Want::Git { workspace } => crate::git::status(cx, prefix, workspace, answer),
        Want::WorkingDiff { workspace, file } => crate::git::diff(cx, prefix, workspace, file, answer),
        Want::Terminal { session } => crate::terminal::tail(cx, prefix, session, answer),
        Want::Folder { workspace, path } => crate::files::folder(cx, prefix, workspace, path, answer),
        Want::File { workspace, path } => crate::files::file(cx, prefix, workspace, path, answer),
        Want::Picture { session, entry, index } => picture(cx, prefix, session, (*entry, *index), answer),
        Want::Preview { workspace, path } => crate::files::preview(cx, prefix, workspace, path, answer),
        other => crate::host::extras_host().fetch(prefix, other, answer),
    }
}

fn picture(cx: &State, prefix: &str, session: &str, (entry, index): (u64, usize), answer: Answer) {
    let Some((_, tab)) = crate::finding::find_tab(cx, prefix, session) else {
        return answer.refuse(t("Den Thread gibt es auf dem Mac nicht mehr."));
    };
    let thread = tab.view_snapshot();
    answer.detail_after(Off::Lane(&ide_core::lane::READS), move || {
        ide_agent_host::pictures::detail(&thread, entry, index)
    });
}

#[cfg(test)]
mod tests {
    use ide_companion::Outcome;

    use super::*;
    use crate::testing::{answer, stage};

    #[test]
    fn each_fetch_goes_to_the_module_that_knows_its_kind() {
        let stage = stage(Vec::new());
        let (cx, _) = stage.linked("mac");
        let fetched = |want: Want| {
            let (sent, got) = answer();
            fetch(&cx, "mac", &want, sent);
            got.try_recv().ok().map(|forwarded| forwarded.outcome)
        };
        let refused = |why: &str| Some(Outcome::Refused(why.to_owned()));
        let workspace = || "mac-1".to_owned();
        let path = || "a.txt".to_owned();
        let no_workspace = crate::no_workspace();
        assert_eq!(fetched(Want::Git { workspace: workspace() }), refused(no_workspace));
        assert_eq!(
            fetched(Want::WorkingDiff {
                workspace: workspace(),
                file: "../a.txt".into()
            }),
            refused(&crate::outside())
        );
        assert_eq!(
            fetched(Want::Terminal {
                session: "mac-1-7".into()
            }),
            refused(splat_i18n::t("Das Terminal ist auf dem Mac nicht mehr offen."))
        );
        for want in [
            Want::Folder {
                workspace: workspace(),
                path: path(),
            },
            Want::File {
                workspace: workspace(),
                path: path(),
            },
            Want::Preview {
                workspace: workspace(),
                path: path(),
            },
        ] {
            assert_eq!(fetched(want), refused(no_workspace));
        }
        assert_eq!(
            fetched(Want::Ci { workspace: workspace() }),
            refused(splat_i18n::t("Das kann diese App auf dem Mac nicht."))
        );
        #[cfg(feature = "checkpoints")]
        {
            let gone = refused(splat_i18n::t("Den Thread gibt es auf dem Mac nicht mehr."));
            assert_eq!(
                fetched(Want::Changes {
                    session: "mac-1-2".into()
                }),
                gone
            );
            assert_eq!(
                fetched(Want::CheckpointDiff {
                    session: "mac-1-2".into(),
                    checkpoint: "1".into(),
                    file: path(),
                }),
                gone
            );
        }
    }
}
