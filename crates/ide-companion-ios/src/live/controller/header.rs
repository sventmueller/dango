//! The head of the terminal's screen: the program in front with its mark, the workspace and the state of the
//! connection below, and the menu of what else there is to do.

use ide_companion::{Action, agent_colour};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::NSArray;
use objc2_ui_kit::{
    NSObjectUIAccessibility as _, UIBarButtonItem, UIColor, UIContentSizeCategoryAdjusting as _, UIImage, UIImageView,
    UILabel, UILayoutConstraintAxis, UIMenu, UIMenuElement, UIPasteboard, UIStackView, UIStackViewAlignment, UIView,
    UIViewContentMode,
};
use splat_i18n::{t, tf};

use super::super::chips::chips;
use super::super::frames::Program;
use super::super::screen::Screen;
use super::super::switcher::Chosen;
use super::LiveController;
use crate::appearance::{agent_name, ns};
use crate::screen;
use crate::sessions::SessionsController;
use crate::view_kit::{Text, activate, label, round, stack};

/// The side of the program's mark.
const MARK: f64 = 32.0;

/// Where a terminal runs.
#[derive(Clone, Default)]
pub(crate) struct Place {
    pub(crate) workspace: String,
    /// The server it runs on, `None` for a Mac.
    pub(crate) server: Option<String>,
    /// The list of the workspace's sessions it was opened from.
    pub(crate) list: Weak<SessionsController>,
}

impl Place {
    /// What closing a terminal there does.
    pub(crate) fn closing(&self) -> String {
        match &self.server {
            Some(server) => tf(
                "Das Terminal schließt auf {}. Ein Befehl, der darin läuft, endet.",
                &[server],
            ),
            None => t("Das Terminal schließt auf dem Mac. Ein Befehl, der darin läuft, endet.").to_owned(),
        }
    }
}

pub(super) struct Header {
    root: Retained<UIStackView>,
    mark: Retained<UIImageView>,
    title: Retained<UILabel>,
    below: Retained<UILabel>,
}

impl Header {
    pub(super) fn new(mtm: MainThreadMarker) -> Header {
        let mark = UIImageView::new(mtm);
        mark.setContentMode(UIViewContentMode::Center);
        // SAFETY: the colour is a valid object the view retains.
        unsafe { mark.setTintColor(Some(&UIColor::whiteColor())) };
        mark.setIsAccessibilityElement(false, mtm);
        round(&mark, 8.0);
        activate(&[
            mark.widthAnchor().constraintEqualToConstant(MARK),
            mark.heightAnchor().constraintEqualToConstant(MARK),
        ]);
        let title = label(mtm, "", &Text::Headline.font(), &UIColor::labelColor(), 1);
        let below = label(mtm, "", &Text::Caption.font(), &UIColor::secondaryLabelColor(), 1);
        let texts: [&UIView; 2] = [&title, &below];
        let texts = stack(
            mtm,
            &texts,
            UILayoutConstraintAxis::Vertical,
            0.0,
            UIStackViewAlignment::Leading,
        );
        let parts: [&UIView; 2] = [&mark, &texts];
        let root = stack(
            mtm,
            &parts,
            UILayoutConstraintAxis::Horizontal,
            8.0,
            UIStackViewAlignment::Center,
        );
        super::bound_text(&root);
        for text in [&title, &below] {
            text.setAdjustsFontForContentSizeCategory(true);
        }
        Header {
            root,
            mark,
            title,
            below,
        }
    }

    fn show(&self, program: Program, name: Option<&str>, title: &str, below: &str) {
        let agent = name.filter(|_| program == Program::Agent);
        let (symbol, colour) = match agent {
            Some(agent) => (
                "sparkle",
                agent_colour(agent).map_or_else(UIColor::tintColor, crate::appearance::rgb),
            ),
            None => ("apple.terminal", UIColor::darkGrayColor()),
        };
        self.mark.setImage(UIImage::systemImageNamed(&ns(symbol)).as_deref());
        self.mark.setBackgroundColor(Some(&colour));
        let title = agent.map_or_else(|| name.unwrap_or(title).to_owned(), agent_name);
        self.title.setText(Some(&ns(&title)));
        self.below.setText(Some(&ns(below)));
    }
}

impl LiveController {
    /// Puts the head and its menu into the navigation bar.
    pub(super) fn head(&self, header: &Header) {
        self.navigationItem().setTitleView(Some(&header.root));
        self.offer(None);
    }

    /// Shows the menu at the end of the bar, with `notice` beside it.
    pub(super) fn offer(&self, notice: Option<Retained<UIBarButtonItem>>) {
        let mtm = self.mtm();
        let weak = Weak::from(self);
        let copy = screen::action(mtm, t("Ausgabe kopieren"), Some("doc.on.doc"), move || {
            if let Some(canvas) = weak.load().as_ref().and_then(|this| this.canvas()) {
                // SAFETY: the pasteboard copies the string.
                unsafe { UIPasteboard::generalPasteboard().setString(Some(&ns(&canvas.screen(Screen::text)))) };
            }
        });
        let weak = Weak::from(self);
        let close = screen::destructive(mtm, t("Terminal schließen"), "xmark", move || {
            if let Some(this) = weak.load() {
                this.confirm_close();
            }
        });
        let items: Vec<Retained<UIMenuElement>> = vec![copy.into_super(), close.into_super()];
        let menu = UIMenu::menuWithTitle_children(&ns(""), &NSArray::from_retained_slice(&items), mtm);
        let more = UIBarButtonItem::initWithImage_menu(
            UIBarButtonItem::alloc(mtm),
            UIImage::systemImageNamed(&ns("ellipsis")).as_deref(),
            Some(&menu),
        );
        more.setAccessibilityLabel(Some(&ns(t("Weitere Befehle"))), mtm);
        let items: Vec<Retained<UIBarButtonItem>> = std::iter::once(more).chain(notice).collect();
        self.navigationItem()
            .setRightBarButtonItems(Some(&NSArray::from_retained_slice(&items)));
    }

    fn confirm_close(&self) {
        let ivars = self.ivars();
        let title = self.title().map(|title| title.to_string()).unwrap_or_default();
        let weak = Weak::from(self);
        screen::confirm(
            self,
            &tf("„{}“ schließen?", &[&title]),
            &ivars.place.closing(),
            t("Schließen"),
            true,
            move || {
                let Some(this) = weak.load() else { return };
                let action = Action::Close {
                    session: this.ivars().session.clone(),
                };
                screen::perform(&*this, action, this.ivars().demo, |this: &Self, done| {
                    if done && let Some(navigation) = this.navigationController() {
                        navigation.popViewControllerAnimated(true);
                    }
                });
            },
        );
    }

    /// Names the program in front, the workspace and the state of the connection.
    pub(super) fn name(&self, header: &Header) {
        let ivars = self.ivars();
        let front = ivars.front.borrow();
        let below: Vec<&str> = [ivars.place.workspace.as_str(), self.state()]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect();
        let title = self.title().map(|title| title.to_string()).unwrap_or_default();
        header.show(front.program, front.name.as_deref(), &title, &below.join(" · "));
    }

    /// Offers the workspace's terminals to switch to.
    pub(crate) fn offer_terminals(&self) {
        let ivars = self.ivars();
        let (Some(parts), Some(list)) = (ivars.parts.get(), ivars.place.list.load()) else {
            return;
        };
        let chips = chips(&list.terminals(), &ivars.session, agent_name);
        parts.switcher.show(chips, list.starts());
    }

    pub(super) fn chosen(&self, chosen: Chosen) {
        let Some(list) = self.ivars().place.list.load() else {
            return;
        };
        match chosen {
            Chosen::Terminal(session, title) => list.show_terminal(&session, &title, false),
            Chosen::New => list.new_terminal(self),
        }
    }
}
