//! Changing a value of the stopped program from the inspector, by a double click or the context menu, and completing
//! what is typed into the debug console with Tab or Escape (E377).

use std::rc::Rc;

use ide_dap::model::edit::{Target, complete};
use ide_dap::model::variables::Row;
use ide_dap::{Completion, Error, FrameId, VariablesRef};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSTextField, NSTextView};
use objc2_foundation::{NSPoint, NSRange};
use splat_i18n::{t, tf};

use super::console::{ConsoleTab, Offered};
use super::host::with_panel;
use super::lists::row_of;
use super::panel::DebugPanel;
use ide_ui_common::util::{main_soon, ns, set_target};
use ide_ui_common::workspace_host::Notices;

/// The most completions the menu below the console's field lists.
const MENU_LIMIT: usize = 50;

/// Asks session `id` to change `target` to `value` in `frame`; the inspector fetches what it shows again after.
pub(crate) fn ask_set_value(debug: &DebugPanel, id: u64, frame: i64, target: Target, value: &str, generation: u64) {
    let Some(session) = debug.ivars().running.get(id) else {
        return;
    };
    let panel = debug.id();
    let reply = Box::new(move |answer: Result<ide_dap::Evaluation, Error>| {
        main_soon(move || {
            with_panel(panel, |p| match answer {
                Ok(_) => {
                    let effects = p.model().value_set(generation);
                    p.apply_soon(effects, false);
                }
                // The program ran on before the answer came; its values are gone.
                Err(Error::NotStopped) => {}
                Err(error) => {
                    if let Some(controller) = p.controller() {
                        controller.show_notice(&tf(
                            "Der Wert ließ sich nicht ändern: {}",
                            &[&ide_core::explain::Explain::explain(&error)],
                        ));
                    }
                }
            });
        });
    });
    match target {
        Target::Variable { parent, name } => session.set_variable(VariablesRef(parent), &name, value, reply),
        Target::Expression(expression) => session.set_expression(&expression, value, Some(FrameId(frame)), reply),
    }
}

/// The completions asked for as number `asked` came: one is put in, several are offered in a menu below the
/// field; dropped when another was asked for since or the text changed.
fn completions_came(debug: &DebugPanel, console: &Rc<ConsoleTab>, asked: u64, offered: Offered) {
    let field = console.input();
    if console.completing.get() != asked || field.stringValue().to_string() != offered.text {
        return;
    }
    match offered.completions.as_slice() {
        [] => objc2_app_kit::NSBeep(),
        [only] => put_in(field, &offered.text, offered.caret, only),
        several => {
            let menu = NSMenu::new(debug.mtm());
            menu.setAutoenablesItems(false);
            for (index, completion) in several.iter().take(MENU_LIMIT).enumerate() {
                let item =
                    ide_ui_common::util::item(debug.mtm(), &completion.label, Some(sel!(ideDebugCompletion:)), "");
                item.setTag(isize::try_from(index).unwrap_or(-1));
                set_target(&item, debug);
                menu.addItem(&item);
            }
            *console.offered.borrow_mut() = Some(offered);
            let below = NSPoint::new(0.0, field.frame().size.height + 2.0);
            menu.popUpMenuPositioningItem_atLocation_inView(None, below, Some(field));
            console.offered.borrow_mut().take();
        }
    }
}

/// Puts `completion` into `field`, which held `text` with the caret at `caret`, and the caret after it.
fn put_in(field: &NSTextField, text: &str, caret: usize, completion: &Completion) {
    let (completed, after) = complete(text, caret, completion);
    field.setStringValue(&ns(&completed));
    if let Some(editor) = field.currentEditor() {
        editor.setSelectedRange(NSRange::new(after, 0));
    }
}

impl DebugPanel {
    /// A double click or the context menu on a row of the inspector: asks for its new value where it can change.
    pub(crate) fn edit_clicked_value(&self) {
        let outline = self.ui().inspector.outline.clone();
        let row = outline.clickedRow();
        let Some(Row::Node(path)) = (row >= 0)
            .then(|| outline.itemAtRow(row))
            .flatten()
            .and_then(|item| row_of(&item))
        else {
            return;
        };
        let (name, value) = {
            let model = self.read();
            if model.edit_target(&path).is_none() {
                return;
            }
            let Some(node) = model.variables.node(&path) else {
                return;
            };
            let name = match &path {
                ide_dap::model::variables::Path::Watch(index, below) if below.is_empty() => model
                    .variables
                    .watches
                    .get(*index)
                    .map_or_else(String::new, |w| w.expression.clone()),
                _ => node.name.clone(),
            };
            (name, node.value.clone())
        };
        let Some(window) = self.controller().and_then(|c| c.window()) else {
            return;
        };
        let panel = self.id();
        super::gutter::ask(
            &window,
            t("Wert ändern"),
            &tf(
                "Der neue Wert für {}, wie die Sprache des Programms ihn schreibt.",
                &[&name],
            ),
            &value,
            move |text| {
                with_panel(panel, |p| {
                    let effects = p.model().set_value(&path, &text);
                    p.apply(effects);
                });
            },
        );
    }

    /// Tab or Escape in a console's field: asks its adapter for completions at the caret; whether it took the key.
    pub(crate) fn console_complete(&self, field: &NSTextField, editor: &NSTextView) -> bool {
        let Some(console) = self.ivars().consoles.of_field(field) else {
            return false;
        };
        let Some(id) = console.session.get().filter(|id| self.read().completes(*id)) else {
            return false;
        };
        let Some(session) = self.ivars().running.get(id) else {
            return false;
        };
        let text = field.stringValue().to_string();
        let selected = editor.selectedRange();
        let caret = selected.location + selected.length;
        let frame = super::asks::selected_frame(self, id);
        let asked = console.completing.get() + 1;
        console.completing.set(asked);
        let (panel, tab) = (self.id(), console.tab);
        let column = u32::try_from(caret + 1).unwrap_or(u32::MAX);
        let asked_text = text.clone();
        session.completions(
            &asked_text,
            column,
            frame,
            Box::new(move |answer| {
                let Ok(completions) = answer else { return };
                main_soon(move || {
                    with_panel(panel, |p| {
                        let Some(console) = tab.and_then(|tab| p.ivars().consoles.of_tab(tab)) else {
                            return;
                        };
                        let offered = Offered {
                            text,
                            caret,
                            completions,
                        };
                        completions_came(p, &console, asked, offered);
                    });
                });
            }),
        );
        true
    }

    /// A completion of the menu below a console's field was chosen.
    pub(crate) fn completion_chosen(&self, sender: Option<&AnyObject>) {
        let Some(index) = sender
            .and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>())
            .and_then(|item| usize::try_from(item.tag()).ok())
        else {
            return;
        };
        for console in self.ivars().consoles.all() {
            let offered = console.offered.borrow_mut().take();
            if let Some(offered) = offered
                && let Some(completion) = offered.completions.get(index)
            {
                put_in(console.input(), &offered.text, offered.caret, completion);
            }
        }
    }
}
