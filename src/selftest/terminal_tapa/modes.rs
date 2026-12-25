//! The keyboard's other ways through a terminal: copy mode from its shortcut and from the menu, moving, searching,
//! selecting and copying with Vim's keys; the input field with Vim's keys; and the 3D view's four ways and the cell
//! the mouse finds in each.

use ide_terminal::ratty::CameraKind;
use objc2::rc::Retained;
use objc2::{msg_send, sel};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSString};
use splat_i18n::{t, tf};

use super::super::{check, helpers};
use super::{Run, bring_back, command, controller_of, has_line, pasted_text, stop, wait};
use crate::terminal::TerminalView;
use ide_ui_terminal::probe::TerminalProbe;

/// A command whose output holds a word its own line does not, and that word.
const PRINT: &str = "printf 'tapa-%s\\n' copied-word\r";
const PRINTED: &str = "tapa-copied-word";
/// What the input field holds when Vim's keys take over, and what is left after `bdw`.
const VIM_LINE: &str = "echo tapa-vim one two";
const VIM_CHANGED: &str = "echo tapa-vim one ";

/// Presses the key `code` that types `characters`, `ignoring` without the modifiers, on `target` with `flags`.
fn press(target: &NSView, code: u16, characters: &str, ignoring: &str, flags: NSEventModifierFlags) {
    if let Some(event) = key_event(target.window().as_deref(), code, characters, ignoring, flags) {
        // SAFETY: `keyDown:` takes the event, which lives for the call.
        let () = unsafe { msg_send![target, keyDown: &*event] };
    }
}

fn key_event(
    window: Option<&NSWindow>,
    code: u16,
    characters: &str,
    ignoring: &str,
    flags: NSEventModifierFlags,
) -> Option<Retained<NSEvent>> {
    NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown,
        NSPoint::ZERO,
        flags,
        0.0,
        window.map_or(0, NSWindow::windowNumber),
        None,
        &NSString::from_str(characters),
        &NSString::from_str(ignoring),
        false,
        code,
    )
}

fn escape(target: &NSView) {
    press(target, 53, "\u{1b}", "\u{1b}", NSEventModifierFlags::empty());
}

fn control(target: &NSView, code: u16, letter: char) {
    let typed = char::from_u32(u32::from(letter) & 0x1f).unwrap_or(letter).to_string();
    press(target, code, &typed, &letter.to_string(), NSEventModifierFlags::Control);
}

/// Copy mode's status, which the self-test's hook reads without feeding it a key.
fn copy_status(view: &TerminalView) -> String {
    view.copy_keys("")
}

/// ⇧⌘C turns copy mode on through the app's key monitor; `?` searches back, `vE` selects the word and `y` copies it
/// and leaves.
pub(super) fn copy_mode(run: Run) {
    bring_back(&run);
    let Some(view) = ide_ui_terminal::probe::view(run.id) else {
        return stop(&run, "the terminal is open");
    };
    let before = view.prompts();
    view.type_text(PRINT);
    let printed = move |view: &TerminalView| has_line(view, PRINTED) && view.prompts() > before;
    wait(&run.clone(), 10, printed, move |printed| {
        let (Some(view), Some(controller)) = (ide_ui_terminal::probe::view(run.id), controller_of(&run)) else {
            return stop(&run, "the terminal and the folder's window are open");
        };
        let window = view.window();
        let shortcut = window.as_deref().zip(key_event(
            window.as_deref(),
            8,
            "C",
            "c",
            NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
        ));
        let taken = shortcut
            .is_some_and(|(window, event)| crate::terminal::keys::run_shortcut(controller.context(), window, &event));
        let on = view.in_copy_mode();
        view.type_text("?tapa-copied\r");
        view.type_text("vE");
        let selecting = copy_status(&view);
        view.type_text("y");
        let copied = pasted_text();
        check(
            "⇧⌘C turns copy mode on, where ? finds a word of the output, vE selects it and y copies it and leaves",
            printed
                && taken
                && on
                && selecting.contains(t("Kopiermodus: Zeichen"))
                && !view.in_copy_mode()
                && copied.as_deref() == Some(PRINTED),
            format!(
                "shortcut {taken}, on {on}; {selecting}; copied {copied:?} | {}",
                helpers::terminal_text(run.id)
            ),
        );
        copy_mode_menu(run);
    });
}

/// The menu's command turns copy mode on too; a search that finds nothing says so, ⌃V selects a block, and Escape
/// leaves the selection and then copy mode without copying.
fn copy_mode_menu(run: Run) {
    let chosen = command(&run, t("Auswahl mit der Tastatur"));
    let Some(view) = ide_ui_terminal::probe::view(run.id) else {
        return stop(&run, "the terminal is open");
    };
    let on = view.in_copy_mode();
    view.type_text("/tapa-nowhere\r");
    let missing = copy_status(&view);
    control(&view, 9, 'v');
    let block = copy_status(&view);
    escape(&view);
    let selection_left = copy_status(&view);
    escape(&view);
    let off = !view.in_copy_mode();
    check(
        "the menu's command turns copy mode on, a search without a match says so, ⌃V selects a block and Escape \
         leaves it and then copy mode without copying",
        chosen
            && on
            && missing.contains(&tf("Nicht gefunden: {}", &["tapa-nowhere"]))
            && block.contains(t("Kopiermodus: Block"))
            && selection_left.contains("selection None")
            && off
            && pasted_text().as_deref() == Some(PRINTED),
        format!("chosen {chosen}, on {on}; {missing}; {block}; {selection_left}; off {off}"),
    );
    vim_on(run);
}

/// The Terminal settings page's switch gives the input field Vim's keys, and the View menu shows the field.
fn vim_on(run: Run) {
    let switched = super::switch(sel!(ideToggleTerminalInputVim:), true);
    bring_back(&run);
    let shown = command(&run, t("Eingabefeld ein-/ausblenden"));
    let context = controller_of(&run).map(|controller| std::rc::Rc::clone(controller.context()));
    let ready = move |view: &TerminalView| {
        view.field_shown() && context.as_ref().is_some_and(|cx| cx.terminals().config().input.vim)
    };
    wait(&run.clone(), 5, ready, move |ready| {
        if switched && shown && ready {
            vim_keys(run);
        } else {
            check(
                "the settings page's switch gives the shown input field Vim's keys",
                false,
                format!("switched {switched}, shown {shown}, ready {ready}"),
            );
            vim_off(run);
        }
    });
}

/// In the field, Escape enters Normal mode, `bdw` deletes the last word, `u` takes it back, `yy` yanks the line into
/// Vim's own register without changing it, and ⌃C empties the field back in Insert mode; `k` on the empty line brings
/// the history's last command.
fn vim_keys(run: Run) {
    let Some(view) = ide_ui_terminal::probe::view(run.id) else {
        return stop(&run, "the terminal is open");
    };
    let Some(field) = super::field::field_text(&view) else {
        return stop(&run, "the input field shows");
    };
    let plain = |code: u16, typed: &str| press(&field, code, typed, typed, NSEventModifierFlags::empty());
    view.type_into_field(VIM_LINE);
    escape(&field);
    for (code, typed) in [(0x0b, "b"), (0x02, "d"), (0x0d, "w")] {
        plain(code, typed);
    }
    let (changed, hint) = view.field_contents();
    let normal = view.field_vim_keys("");
    plain(0x20, "u");
    let undone = view.field_contents().0;
    plain(0x10, "y");
    plain(0x10, "y");
    let yanked = view.field_contents().0;
    control(&field, 8, 'c');
    let cleared = view.field_vim_keys("");
    escape(&field);
    plain(0x28, "k");
    let older = view.field_contents().0;
    control(&field, 8, 'c');
    check(
        "Vim's keys in the input field: Escape enters Normal mode, bdw deletes the last word, u takes it back, yy \
         leaves the line as it is and ⌃C empties the field in Insert mode",
        changed == VIM_CHANGED
            && normal.ends_with("mode Normal")
            && undone == VIM_LINE
            && yanked == VIM_LINE
            && cleared.starts_with("text \"\"")
            && cleared.ends_with("mode Insert"),
        format!("{changed:?} beside {hint:?}; {normal}; undone {undone:?}; yanked {yanked:?}; {cleared}"),
    );
    check(
        "k in Normal mode on the field's first line brings the history's last command",
        !older.is_empty(),
        format!("{older:?}"),
    );
    vim_submit(run, &view, &field);
}

/// Return in Normal mode runs the field's command.
fn vim_submit(run: Run, view: &TerminalView, field: &NSView) {
    let before = view.prompts();
    view.type_into_field("echo tapa-vim-sent");
    escape(field);
    press(field, 36, "\r", "\r", NSEventModifierFlags::empty());
    let ran = move |view: &TerminalView| has_line(view, "tapa-vim-sent") && view.prompts() > before;
    wait(&run.clone(), 10, ran, move |ran| {
        let contents = ide_ui_terminal::probe::view(run.id).map(|view| view.field_contents());
        check(
            "Return in the field's Normal mode runs its command",
            ran && contents.as_ref().is_some_and(|(text, _)| text.is_empty()),
            format!("{contents:?} | {}", helpers::terminal_text(run.id)),
        );
        vim_off(run);
    });
}

/// The field goes away again and Vim's keys off.
fn vim_off(run: Run) {
    bring_back(&run);
    let hidden = command(&run, t("Eingabefeld ein-/ausblenden"));
    let switched = super::switch(sel!(ideToggleTerminalInputVim:), false);
    bring_back(&run);
    wait(
        &run.clone(),
        5,
        |view| !view.field_shown(),
        move |gone| {
            if !(hidden && switched && gone) {
                check(
                    "the input field hides and Vim's keys go off again",
                    false,
                    format!("hidden {hidden}, switched {switched}, gone {gone}"),
                );
            }
            three_d(run);
        },
    );
}

fn near(a: NSPoint, b: NSPoint) -> bool {
    (a.x - b.x).abs() < 2.0 && (a.y - b.y).abs() < 2.0
}

/// The 3D view runs through orthographic, perspective and the Möbius band back to flat; the middle of the view finds
/// the middle of the terminal in the two flat cameras and a place on the twisted band in the Möbius one, and a corner
/// beside the tilted surface finds none.
fn three_d(run: Run) {
    let Some(view) = ide_ui_terminal::probe::view(run.id) else {
        return stop(&run, "the terminal is open");
    };
    let size = view.bounds().size;
    let middle = NSPoint::new(size.width / 2.0, size.height / 2.0);
    let corner = NSPoint::new(2.0, 2.0);
    let flat = (view.camera_3d(), view.flat_point(corner));
    let mut kinds = Vec::new();
    let mut middles = Vec::new();
    let mut ortho_corner = None;
    for _ in 0..4 {
        view.cycle_3d();
        let kind = view.camera_3d();
        kinds.push(kind);
        if kind.is_some() {
            middles.push(view.flat_point(middle));
        }
        if kind == Some(CameraKind::Ortho) {
            ortho_corner = Some(view.flat_point(corner));
        }
    }
    check(
        "the 3D view runs through orthographic, perspective and the Möbius band back to flat, and the mouse finds the \
         middle of the terminal in each and nothing beside the surface",
        flat == (None, Some(corner))
            && kinds
                == [
                    Some(CameraKind::Ortho),
                    Some(CameraKind::Persp),
                    Some(CameraKind::Mobius),
                    None,
                ]
            && middles.len() == 3
            && middles[..2]
                .iter()
                .all(|found| found.is_some_and(|found| near(found, middle)))
            && middles[2].is_some()
            && ortho_corner == Some(None)
            && view.flat_point(corner) == Some(corner),
        format!("flat {flat:?}; {kinds:?}; middles {middles:?} of {middle:?}; ortho corner {ortho_corner:?}"),
    );
    super::palette::flat(run);
}
