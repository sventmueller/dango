//! The chips of a compose field's attachments above its text, each with a button that drops it, and of what its owner
//! offers to attach.

use std::path::Path;
use std::sync::Arc;

use ide_thread::Attachment;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSBox, NSButton, NSColor};
use splat_i18n::{t, tf};

use super::ComposeField;
use crate::{format, style, ui};

/// An attachment's name and symbol, whether it is outside text, and its picture.
type Chip = ((String, &'static str), bool, Option<Arc<[u8]>>);

impl ComposeField {
    /// Shows the attachments as they are now.
    pub(crate) fn refresh_chips(&self) {
        let chips = &self.chips;
        for view in chips.arrangedSubviews().iter() {
            chips.removeArrangedSubview(&view);
            view.removeFromSuperview();
        }
        let (names, arriving) = {
            let attached = self.attached.borrow();
            let names: Vec<Chip> = attached
                .list()
                .iter()
                .map(|a| {
                    let picture = match a {
                        Attachment::Image { data, .. } => Some(data.clone()),
                        _ => None,
                    };
                    (
                        chip_name(&self.setup.cwd, a),
                        matches!(a, Attachment::External { .. }),
                        picture,
                    )
                })
                .collect();
            (names, attached.arrivals())
        };
        let offer = self.hooks().and_then(|hooks| hooks.offer());
        for (n, ((name, symbol), outside, picture)) in names.iter().enumerate() {
            let tag = isize::try_from(n).unwrap_or(-1);
            let removal = tf("{} entfernen", &[name]);
            if let Some(picture) = picture {
                let remove = ui::symbol_button(
                    self.mtm,
                    "xmark.circle.fill",
                    &removal,
                    style::chat(13.0),
                    &self.target,
                    sel!(ideFieldRemove:),
                    tag,
                );
                chips.addArrangedSubview(&ui::picture_tile(
                    self.mtm,
                    picture,
                    name,
                    Some(&remove),
                    &self.pictures,
                ));
                continue;
            }
            let remove = ui::symbol_button(
                self.mtm,
                "xmark",
                &removal,
                style::chat(8.0),
                &self.target,
                sel!(ideFieldRemove:),
                tag,
            );
            chips.addArrangedSubview(&chip(self.mtm, symbol, name, &remove, (false, *outside)));
        }
        for _ in 0..arriving {
            let name = ui::label(
                self.mtm,
                t("Bild"),
                &style::chat_small(),
                &NSColor::secondaryLabelColor(),
            );
            chips.addArrangedSubview(&ui::row(self.mtm, 3.0, &[&ui::spinner(self.mtm), &name]));
        }
        if let Some(offer) = &offer {
            let take = ui::symbol_button(
                self.mtm,
                "plus.circle",
                t("Auswahl anhängen"),
                style::chat(10.0),
                &self.target,
                sel!(ideFieldUseOffer:),
                0,
            );
            let label = tf("Auswahl: {}", &[offer]);
            chips.addArrangedSubview(&chip(self.mtm, "text.cursor", &label, &take, (true, false)));
        }
        chips.addArrangedSubview(&ui::spacer(self.mtm));
        chips.setHidden(names.is_empty() && arriving == 0 && offer.is_none());
    }
}

/// The name and symbol of `attachment`'s chip, paths short within the project at `cwd`.
pub(crate) fn chip_name(cwd: &Path, attachment: &Attachment) -> (String, &'static str) {
    match attachment {
        Attachment::Image { name, .. } => (name.clone().unwrap_or_else(|| t("Bild").to_string()), "photo"),
        Attachment::File { path, lines } => {
            let mut name = format::short_path(&path.to_string_lossy(), cwd);
            if let Some((a, b)) = lines {
                name.push_str(&format!(":{a}–{b}"));
            }
            (name, "doc.text")
        }
        Attachment::Selection { path, lines, .. } => (
            format!(
                "{}:{}–{}",
                format::short_path(&path.to_string_lossy(), cwd),
                lines.0,
                lines.1
            ),
            "text.cursor",
        ),
        Attachment::External { label, .. } => (label.clone(), "globe"),
        Attachment::Unknown(_) => (
            t("Dieser Eintrag braucht eine neuere Version der App.").to_string(),
            "questionmark.square.dashed",
        ),
    }
}

/// A chip: offered rather than attached, or with the mark of outside text.
fn chip(
    mtm: MainThreadMarker,
    symbol: &str,
    name: &str,
    button: &NSButton,
    (offered, outside): (bool, bool),
) -> Retained<NSBox> {
    let tone = if offered {
        NSColor::secondaryLabelColor()
    } else {
        NSColor::labelColor()
    };
    let icon = ui::icon(mtm, symbol, name, style::chat(10.0), &NSColor::secondaryLabelColor());
    let label = ui::label(mtm, name, &style::chat_small(), &tone);
    let line = if outside {
        ui::row(mtm, 3.0, &[&icon, &label, &crate::outside::marker(mtm), button])
    } else {
        ui::row(mtm, 3.0, &[&icon, &label, button])
    };
    let border = if offered {
        NSColor::controlAccentColor().colorWithAlphaComponent(0.6)
    } else if outside {
        NSColor::systemOrangeColor().colorWithAlphaComponent(0.6)
    } else {
        NSColor::separatorColor()
    };
    ui::framed(mtm, &line, &border, None, 5.0, ui::insets(2.0, 5.0, 2.0, 4.0))
}
