//! The Objective-C side of an agent tab: the timeline's data source and delegate, and the target of every control in
//! the tab but the compose field's. Each call finds the tab by its key and hands over.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSControl, NSControlTextEditingDelegate, NSMenuItem, NSTableColumn, NSTableRowView, NSTableView,
    NSTableViewDataSource, NSTableViewDelegate, NSView,
};
use objc2_foundation::NSObjectProtocol;
use objc2_quartz_core::CADisplayLink;

use super::cards::{Part, unpack};
use super::tab::AgentTab;
use crate::AgentKey;
use ide_ui_common::util::guarded;

pub(crate) struct TargetIvars {
    key: AgentKey,
    /// The state that holds the agent tabs.
    agents: std::rc::Weak<crate::State>,
}

/// The tag of the control or menu item that sent an action.
pub(crate) fn tag(sender: Option<&AnyObject>) -> isize {
    let Some(sender) = sender else { return -1 };
    if let Some(item) = sender.downcast_ref::<NSMenuItem>() {
        return item.tag();
    }
    sender.downcast_ref::<NSControl>().map_or(-1, |control| control.tag())
}

fn row(row: isize) -> usize {
    usize::try_from(row).unwrap_or(usize::MAX)
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `AgentTarget` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentTarget"]
    #[ivars = TargetIvars]
    pub(crate) struct AgentTarget;

    unsafe impl NSObjectProtocol for AgentTarget {}

    unsafe impl NSControlTextEditingDelegate for AgentTarget {}

    unsafe impl NSTableViewDataSource for AgentTarget {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, _table: &NSTableView) -> isize {
            guarded(0, || {
                self.tab().map_or(0, |tab| isize::try_from(tab.timeline().table_rows()).unwrap_or(0))
            })
        }
    }

    unsafe impl NSTableViewDelegate for AgentTarget {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for(&self, _table: &NSTableView, _column: Option<&NSTableColumn>, index: isize) -> Option<Retained<NSView>> {
            guarded(None, || self.tab()?.timeline().cell(row(index)))
        }

        #[unsafe(method(tableView:heightOfRow:))]
        fn height_of(&self, _table: &NSTableView, index: isize) -> f64 {
            guarded(20.0, || self.tab().map_or(20.0, |tab| tab.timeline().row_height(row(index))))
        }

        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn row_view(&self, _table: &NSTableView, index: isize) -> Option<Retained<NSTableRowView>> {
            guarded(None, || Some(self.tab()?.timeline().row_view(row(index))))
        }
    }

    impl AgentTarget {
        #[unsafe(method(ideAgentGlide:))]
        fn glide(&self, link: &CADisplayLink) {
            guarded((), || {
                if let Some(tab) = self.tab() {
                    tab.timeline().glide_frame(link);
                }
            });
        }

        #[unsafe(method(ideAgentToggle:))]
        fn toggle(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, |tab, id, what| {
                if let Some(part) = Part::from_tag(what) {
                    tab.timeline().toggle(id, part);
                }
            });
        }



        #[unsafe(method(ideAgentPermission:))]
        fn permission(&self, sender: Option<&AnyObject>) {
            let view = sender.and_then(|s| s.downcast_ref::<NSView>()).map(NSView::retain);
            self.on_entry(sender, |tab, id, what| {
                beep_unless(tab.request(id).permission(what, view.as_deref()));
            });
        }

        #[unsafe(method(ideAgentAllowRule:))]
        fn allow_rule(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, |tab, id, what| {
                beep_unless(tab.request(id).allow_rule(usize::from(what)));
            });
        }

        #[unsafe(method(ideAgentAnswer:))]
        fn answer(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, |tab, id, what| {
                beep_unless(tab.request(id).answer(what >> 4, what & 0xf));
            });
        }

        #[unsafe(method(ideAgentAnswerOther:))]
        fn answer_other(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, |tab, id, what| tab.request(id).answer_other(what));
        }

        #[unsafe(method(ideAgentPlan:))]
        fn plan(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, |tab, id, what| beep_unless(tab.request(id).plan(what)));
        }

        #[unsafe(method(ideAgentDecline:))]
        fn decline(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, |tab, id, _| beep_unless(tab.request(id).decline()));
        }







        #[unsafe(method(ideAgentPlanShowNote:))]
        fn plan_show_note(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let (Some((state, tab)), Ok(note)) = (self.found(), usize::try_from(tag(sender))) {
                    crate::plan::plan_show_note(&tab, &state, note as u64);
                }
            });
        }

        #[unsafe(method(ideAgentPlanCancel:))]
        fn plan_cancel(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(state) = self.ivars().agents.upgrade() {
                    super::plan::close_comment(&state);
                }
            });
        }

        #[unsafe(method(ideAgentPlanComment:))]
        fn plan_comment(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, crate::plan::plan_comment);
        }

        #[unsafe(method(ideAgentPlanCommit:))]
        fn plan_commit(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, |tab, id, _| crate::plan::plan_commit(tab, id));
        }

        #[unsafe(method(ideAgentPlanEditNote:))]
        fn plan_edit_note(&self, sender: Option<&AnyObject>) {
            let anchor = sender.and_then(|s| s.downcast_ref::<NSView>()).map(|v| v.retain());
            self.on_index(sender, |tab, note| {
                if let Some(anchor) = &anchor {
                    crate::plan::plan_edit_note(tab, note as u64, anchor);
                }
            });
        }

        #[unsafe(method(ideAgentPlanOpen:))]
        fn plan_open(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, |tab, id, _| crate::plan::open_plan(tab, id));
        }

        #[unsafe(method(ideAgentPlanRemoveNote:))]
        fn plan_remove_note(&self, sender: Option<&AnyObject>) {
            self.on_index(sender, |tab, note| crate::plan::plan_remove_note(tab, note as u64));
        }

        #[unsafe(method(ideAgentRewind:))]
        fn rewind(&self, sender: Option<&AnyObject>) {
            let view = sender.and_then(|s| s.downcast_ref::<NSView>()).map(NSView::retain);
            self.on_entry(sender, |tab, id, _| crate::rewind_actions::rewind_menu(tab, id, view.as_deref()));
        }

        #[unsafe(method(ideAgentRewindPick:))]
        fn rewind_pick(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, crate::rewind_actions::rewind);
        }

        /// Opens the settings of the own agent, where an app has one.
        #[unsafe(method(ideAgentSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                #[cfg(feature = "own-agent")]
                if let Some(mtm) = objc2::MainThreadMarker::new() {
                    crate::host::host().show_agent_settings(mtm);
                }
            });
        }

        #[unsafe(method(ideAgentStopTask:))]
        fn stop_task(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, |tab, id, _| tab.request(id).stop_task_of());
        }

        #[unsafe(method(ideAgentBackground:))]
        fn background(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, |tab, id, _| tab.request(id).move_to_background());
        }

        #[unsafe(method(ideAgentShowOutput:))]
        fn show_output(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, |tab, id, _| tab.request(id).show_output_of());
        }

        #[unsafe(method(ideAgentOpenPath:))]
        fn open_path(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, |tab, id, _| tab.open_path_of(id));
        }

        #[unsafe(method(ideAgentSignIn:))]
        fn sign_in(&self, sender: Option<&AnyObject>) {
            self.on_tab(|tab| tab.sign_in(usize::try_from(tag(sender)).unwrap_or(0)));
        }


        #[unsafe(method(ideAgentSend:))]
        fn send(&self, _sender: Option<&AnyObject>) {
            self.on_tab(AgentTab::send_or_stop);
        }

        #[unsafe(method(ideAgentAttach:))]
        fn attach(&self, _sender: Option<&AnyObject>) {
            self.on_tab(AgentTab::attach);
        }

        #[unsafe(method(ideAgentSlash:))]
        fn slash(&self, sender: Option<&AnyObject>) {
            self.on_menu(sender, |tab, view| tab.menus.slash(tab, view));
        }

        #[unsafe(method(ideAgentPickCommand:))]
        fn pick_command(&self, sender: Option<&AnyObject>) {
            self.on_index(sender, |tab, index| tab.menus.pick_command(tab, index));
        }

        #[unsafe(method(ideAgentModelMenu:))]
        fn model_menu(&self, sender: Option<&AnyObject>) {
            self.on_menu(sender, |tab, view| tab.menus.model(tab, view));
        }

        #[unsafe(method(ideAgentPickModel:))]
        fn pick_model(&self, sender: Option<&AnyObject>) {
            self.on_index(sender, |tab, index| {
                tab.menus.pick_model(tab, index);
                crate::host::host().thread_changed(tab);
            });
        }

        #[unsafe(method(ideAgentPickEffort:))]
        fn pick_effort(&self, sender: Option<&AnyObject>) {
            self.on_index(sender, |tab, index| {
                tab.menus.pick_effort(tab, index);
                crate::host::host().thread_changed(tab);
            });
        }

        #[unsafe(method(ideAgentModeMenu:))]
        fn mode_menu(&self, sender: Option<&AnyObject>) {
            self.on_menu(sender, |tab, view| tab.menus.mode(tab, view));
        }

        #[unsafe(method(ideAgentPickMode:))]
        fn pick_mode(&self, sender: Option<&AnyObject>) {
            self.on_index(sender, |tab, index| tab.menus.pick_mode(tab, index));
        }

        #[unsafe(method(ideAgentSandbox:))]
        fn sandbox(&self, _sender: Option<&AnyObject>) {
            self.on_tab(AgentTab::toggle_sandbox);
        }

        #[unsafe(method(ideAgentRemoveQueued:))]
        fn remove_queued(&self, sender: Option<&AnyObject>) {
            self.on_index(sender, AgentTab::remove_queued);
        }

        #[unsafe(method(ideAgentBookmark:))]
        fn bookmark(&self, _sender: Option<&AnyObject>) {
            self.on_tab(AgentTab::toggle_bookmark);
        }

        #[unsafe(method(ideAgentHistory:))]
        fn history(&self, sender: Option<&AnyObject>) {
            self.on_menu(sender, |tab, view| tab.menus.history(tab, view));
        }

        #[unsafe(method(ideAgentOpenPast:))]
        fn open_past(&self, sender: Option<&AnyObject>) {
            self.on_index(sender, |tab, index| tab.menus.open_past(tab, index));
        }

        #[unsafe(method(ideAgentNewSession:))]
        fn new_session(&self, _sender: Option<&AnyObject>) {
            self.on_tab(AgentTab::new_session);
        }

        #[unsafe(method(ideAgentRename:))]
        fn rename(&self, _sender: Option<&AnyObject>) {
            self.on_tab(AgentTab::rename);
        }

        #[unsafe(method(ideAgentSubagentList:))]
        fn subagent_list(&self, sender: Option<&AnyObject>) {
            let view = sender.and_then(|s| s.downcast_ref::<NSView>()).map(NSView::retain);
            self.on_tab(|tab| tab.show_work(crate::work::Part::Subagents, view.as_deref()));
        }

        #[unsafe(method(ideAgentBackgroundList:))]
        fn background_list(&self, sender: Option<&AnyObject>) {
            let view = sender.and_then(|s| s.downcast_ref::<NSView>()).map(NSView::retain);
            self.on_tab(|tab| tab.show_work(crate::work::Part::Background, view.as_deref()));
        }

        #[unsafe(method(ideAgentRemoteControl:))]
        fn remote_control(&self, sender: Option<&AnyObject>) {
            self.on_menu(sender, AgentTab::remote_control);
        }

        #[unsafe(method(ideAgentRemoteControlAction:))]
        fn remote_control_action(&self, sender: Option<&AnyObject>) {
            self.on_tab(|tab| tab.menus.remote_action(tab, tag(sender)));
        }

        #[unsafe(method(ideAgentFocusView:))]
        fn focus_view(&self, _sender: Option<&AnyObject>) {
            self.on_tab(AgentTab::toggle_focus_view);
        }

        #[unsafe(method(ideAgentCopy:))]
        fn copy(&self, sender: Option<&AnyObject>) {
            self.on_entry(sender, |tab, id, _| tab.copy_entry(id));
            guarded((), || {
                if let Some(button) = sender.and_then(|s| s.downcast_ref::<objc2_app_kit::NSButton>()) {
                    ide_ui_common::util::acknowledge(button, "checkmark", splat_i18n::t("Kopiert"));
                }
            });
        }

        #[unsafe(method(ideAgentTrust:))]
        fn trust(&self, _sender: Option<&AnyObject>) {
            self.on_tab(AgentTab::trust_workspace);
        }

        #[unsafe(method(ideAgentRunThere:))]
        fn run_there(&self, _sender: Option<&AnyObject>) {
            self.on_tab(AgentTab::ask_run_there);
        }

        #[unsafe(method(ideAgentRetry:))]
        fn retry(&self, _sender: Option<&AnyObject>) {
            self.on_tab(AgentTab::retry);
        }

        #[unsafe(method(ideAgentReadAgain:))]
        fn read_again(&self, _sender: Option<&AnyObject>) {
            self.on_tab(AgentTab::read_again);
        }

        #[unsafe(method(ideAgentInstall:))]
        fn install(&self, _sender: Option<&AnyObject>) {
            self.on_tab(|tab| tab.launcher.install_agent(tab));
        }

    }
);

impl AgentTarget {
    pub(crate) fn new(
        mtm: MainThreadMarker,
        key: AgentKey,
        agents: &std::rc::Rc<crate::State>,
    ) -> Retained<AgentTarget> {
        let this = Self::alloc(mtm).set_ivars(TargetIvars {
            key,
            agents: std::rc::Rc::downgrade(agents),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The state of the AI tabs and the tab the target serves, while that is open.
    fn found(&self) -> Option<(std::rc::Rc<crate::State>, std::rc::Rc<AgentTab>)> {
        let state = self.ivars().agents.upgrade()?;
        let tab = state.tab(self.ivars().key)?;
        Some((state, tab))
    }

    /// The tab the target serves, while it is open.
    fn tab(&self) -> Option<std::rc::Rc<AgentTab>> {
        self.found().map(|(_, tab)| tab)
    }

    fn on_tab(&self, f: impl FnOnce(&AgentTab)) {
        guarded((), || {
            if let Some(tab) = self.tab() {
                f(&tab);
            }
        });
    }

    fn on_entry(&self, sender: Option<&AnyObject>, f: impl FnOnce(&AgentTab, u64, u8)) {
        guarded((), || {
            if let (Some(tab), Some((id, what))) = (self.tab(), unpack(tag(sender))) {
                f(&tab, id, what);
            }
        });
    }

    fn on_index(&self, sender: Option<&AnyObject>, f: impl FnOnce(&AgentTab, usize)) {
        guarded((), || {
            if let (Some(tab), Ok(index)) = (self.tab(), usize::try_from(tag(sender))) {
                f(&tab, index);
            }
        });
    }

    fn on_menu(&self, sender: Option<&AnyObject>, f: impl FnOnce(&AgentTab, &NSView)) {
        guarded((), || {
            let view = sender.and_then(|s| s.downcast_ref::<NSView>());
            if let (Some(tab), Some(view)) = (self.tab(), view) {
                f(&tab, view);
            }
        });
    }
}

/// Beeps when an answer given in a card did not go out; why is reported or was told already.
fn beep_unless(result: Result<(), crate::steer::Refused>) {
    if result.is_err() {
        objc2_app_kit::NSBeep();
    }
}
