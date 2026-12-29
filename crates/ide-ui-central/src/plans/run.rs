//! The sheet with what a report brought.

use std::cell::OnceCell;

use block2::RcBlock;
use ide_automations::{Automation, Run};
use ide_central::wire::Call;
use ide_core::explain::Explained;
use ide_ui_agent_cards::text::CardText;
use ide_ui_agent_kit::markdown::{self, Tone};
use ide_ui_automation::model::{Words, heading};
use ide_ui_automation::when::day_and_time;
use ide_ui_common::util::{guarded, ns};
use ide_ui_common::{build, style};
use ide_ui_settings::form;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSModalResponse, NSView, NSWindow};
use objc2_foundation::NSObject;
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use crate::buttons::default_button;
use crate::host::ask;

/// The height of the part with the text.
const HEIGHT: f64 = 400.0;

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `RunSheet` does not implement Drop.
    /// What the sheet's button tells; the block of the sheet keeps it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECentralRun"]
    #[ivars = OnceCell<Retained<NSWindow>>]
    struct RunSheet;

    unsafe impl NSObjectProtocol for RunSheet {}

    impl RunSheet {
        #[unsafe(method(ideRunDone:))]
        fn done_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(window) = self.ivars().get() {
                    form::sheet::end(window);
                }
            });
        }
    }
);

/// Shows what `run` of `automation` brought on `parent`: the end of it at once, all of it once it was read.
pub(super) fn show(parent: &NSWindow, automation: &Automation, run: &Run) {
    let mtm = parent.mtm();
    let this = RunSheet::alloc(mtm).set_ivars(OnceCell::new());
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let sheet: Retained<RunSheet> = unsafe { msg_send![super(this), init] };
    let done = default_button(mtm, t("Fertig"), &sheet, sel!(ideRunDone:));
    let body = ide_ui_common::util::flipped(mtm);
    build::fixed_width(&body, form::WIDTH);
    fill(mtm, &body, automation, run);
    let page = form::page(mtm, &body);
    let content = crate::sheet::framed(mtm, &page, (HEIGHT, true), &[], &[&done]);
    let window = form::sheet::window(mtm);
    window.setTitle(&ns(&automation.name));
    window.setContentView(Some(&content));
    let _ = sheet.ivars().set(window.clone());
    let kept = RcBlock::new(move |_: NSModalResponse| {
        guarded((), || {
            let _ = &sheet;
        });
    });
    parent.beginSheet_completionHandler(&window, Some(&kept));
    let call = Call::ReadPlan {
        plan: automation.id.clone(),
        started: Some(run.started),
    };
    let automation = automation.clone();
    let body = objc2::rc::Weak::from_retained(&body);
    ask(call, move |answer: Result<Run, Explained>| {
        if let (Some(body), Ok(run)) = (body.load(), answer) {
            fill(mtm, &body, &automation, &run);
        }
    });
}

fn fill(mtm: MainThreadMarker, body: &NSView, automation: &Automation, run: &Run) {
    for old in body.subviews().iter() {
        old.removeFromSuperview();
    }
    let words = Words {
        time: &day_and_time,
        days: &[],
    };
    let size = ide_ui_common::ui_size::scaled(style::BODY);
    let output = run.output.trim();
    let output = if output.is_empty() {
        t("Der Lauf hat nichts gemeldet.")
    } else {
        output
    };
    let laid = markdown::render(mtm, output, size, Tone::Primary);
    let text = CardText::new(mtm, &laid, form::WIDTH, true);
    let views = [
        form::heading(mtm, &automation.name),
        form::note(mtm, &heading(run, &words)),
        text.as_view(),
    ];
    let stack = form::stack(mtm, &views);
    body.addSubview(&stack);
    ide_ui_common::util::pin_edges(&stack, body);
}
