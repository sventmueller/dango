//! The welcome page and what it offers.

use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadOnly, Message, define_class};
use objc2_app_kit::NSView;

use super::{Commands, Of, tag_of};
use crate::window::{open_project_from, toolbar, welcome};

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `WelcomeCommands` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEWelcomeCommands"]
    #[ivars = Of]
    pub(super) struct WelcomeCommands;

    impl WelcomeCommands {
        #[unsafe(method(ideOpenWelcome:))]
        fn open(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                window.tabs().at_end(|| welcome::open(window));
            });
        }

        #[unsafe(method(ideOpenWelcomeRecent:))]
        fn open_recent(&self, sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                if let Some(folder) = sender
                    .and_then(|sender| sender.downcast_ref())
                    .and_then(welcome::folder_of)
                {
                    open_project_from(window.context(), folder, Some(window.retain()));
                }
            });
        }

        #[unsafe(method(ideWelcomeNewAgent:))]
        fn new_agent(&self, sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                if let Some(view) = sender.and_then(|sender| sender.downcast_ref::<NSView>()) {
                    toolbar::agent_clicked_in(window, view);
                }
            });
        }

        #[unsafe(method(ideWelcomeNewOrder:))]
        fn new_order(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(welcome::new_order);
        }

        #[unsafe(method(ideWelcomeResumeSession:))]
        fn resume_session(&self, sender: Option<&AnyObject>) {
            self.ivars()
                .act(|window| welcome::resume_session(window, tag_of(sender)));
        }

        #[unsafe(method(ideWelcomeOpenFile:))]
        fn open_file(&self, sender: Option<&AnyObject>) {
            self.ivars().act(|window| welcome::open_file(window, tag_of(sender)));
        }

        #[unsafe(method(ideWelcomeOpenOrder:))]
        fn open_order(&self, sender: Option<&AnyObject>) {
            self.ivars().act(|window| welcome::open_order(window, tag_of(sender)));
        }
    }
);

impl Commands for WelcomeCommands {}
