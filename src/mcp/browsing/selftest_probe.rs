//! What the self-test opens as an agent on another machine does.

use std::path::Path;
use std::rc::Rc;

use ide_ui_browser::agent::{self, Caller, Page, Who};
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::MainThreadMarker;

use super::{ports_to, reach};
use crate::window::AppContext;

/// An agent on the machine whose project `project` is opens `url`, a server there, in its browser in `workspace`;
/// `done` gets the page, or why there is none.
pub(crate) fn agent_there_opens(
    cx: &Rc<AppContext>,
    (project, workspace): (&Path, WorkspaceId),
    url: &str,
    done: impl FnOnce(Result<Page, String>) + 'static,
) {
    let (back, machine) = (cx.back(), project.to_path_buf());
    reach(project, url, move |reached| {
        let url = match reached {
            Ok(url) => url,
            Err(why) => return done(Err(why.0)),
        };
        back.with(|cx| {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let caller = Caller {
                ports: ports_to(&machine),
                who: Who {
                    machine: Some(machine),
                    workspace,
                    agent: "there".into(),
                },
                errand: "there".into(),
                allow: Rc::new(|_, _, decide| decide(true)),
            };
            agent::open(cx.browser().agents(), mtm, &caller, (&url, false), move |page| {
                done(page.map_err(|why| why.to_string()));
            });
        });
    });
}
