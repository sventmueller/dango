//! The workspace name, with the repository path and branch together above the line counts to its right.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_ui_kit::{
    NSLineBreakMode, NSTextAlignment, UIColor, UIFontDescriptorSymbolicTraits, UILabel, UILayoutConstraintAxis,
    UIStackViewAlignment, UIView, UIViewAutoresizing,
};

use crate::appearance::ns;
use crate::view_kit::{Text, activate, hug, label, stack};

/// The room above and below the row, as a large title has in a navigation bar.
const ABOVE: f64 = 4.0;
const BELOW: f64 = 8.0;
/// The inset of an inset grouped table's sections, which the row lines up with.
const SIDE: f64 = 20.0;

pub(super) struct Header {
    pub(super) root: Retained<UIView>,
    name: Retained<UILabel>,
    location: Retained<UILabel>,
    balance: Retained<UILabel>,
}

impl Header {
    pub(super) fn new(mtm: MainThreadMarker, name: &str) -> Header {
        let title = Text::LargeTitle.with(UIFontDescriptorSymbolicTraits::TraitBold);
        let name = label(mtm, name, &title, &UIColor::labelColor(), 1);
        name.setContentCompressionResistancePriority_forAxis(250.0, UILayoutConstraintAxis::Horizontal);
        let small = Text::Subheadline.font();
        let secondary = UIColor::secondaryLabelColor();
        let location = label(mtm, "", &small, &secondary, 1);
        let balance = label(mtm, "", &small, &secondary, 1);
        for small in [&location, &balance] {
            small.setTextAlignment(NSTextAlignment::Right);
        }
        location.setLineBreakMode(NSLineBreakMode::ByTruncatingHead);
        let side = stack(
            mtm,
            &[&location, &balance],
            UILayoutConstraintAxis::Vertical,
            0.0,
            UIStackViewAlignment::Trailing,
        );
        hug(&side);
        let row = stack(
            mtm,
            &[&name, &side],
            UILayoutConstraintAxis::Horizontal,
            12.0,
            UIStackViewAlignment::Center,
        );
        // SAFETY: reading the line height of a font UIKit just made.
        let tall = unsafe { title.lineHeight() }.ceil();
        let height = ABOVE + tall + BELOW;
        let root = UIView::initWithFrame(
            UIView::alloc(mtm),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, height)),
        );
        root.setAutoresizingMask(UIViewAutoresizing::FlexibleWidth);
        row.setTranslatesAutoresizingMaskIntoConstraints(false);
        root.addSubview(&row);
        activate(&[
            row.topAnchor()
                .constraintEqualToAnchor_constant(&root.topAnchor(), ABOVE),
            row.heightAnchor().constraintEqualToConstant(tall),
            row.leadingAnchor()
                .constraintEqualToAnchor_constant(&root.leadingAnchor(), SIDE),
            row.trailingAnchor()
                .constraintEqualToAnchor_constant(&root.trailingAnchor(), -SIDE),
            side.widthAnchor()
                .constraintLessThanOrEqualToAnchor_multiplier(&row.widthAnchor(), 0.6),
        ]);
        Header {
            root,
            name,
            location,
            balance,
        }
    }

    /// Shows the repository path, branch and any counted line changes.
    pub(super) fn show(&self, path: &str, branch: Option<&str>, balance: Option<(u32, u32)>) {
        let location = match branch {
            Some(branch) if !path.is_empty() => format!("{path} · {branch}"),
            Some(branch) => branch.to_owned(),
            None => path.to_owned(),
        };
        self.location.setText(Some(&ns(&location)));
        match balance {
            Some((0, 0)) => self.balance.setText(Some(&ns("±0"))),
            Some((added, removed)) => {
                let counts = crate::screen::counts(Some(added), Some(removed), "");
                self.balance.setAttributedText(Some(&counts));
            }
            None => self.balance.setText(None),
        }
    }

    /// The point in the table below which the name is out of sight under the navigation bar.
    pub(super) fn name_bottom(&self) -> f64 {
        self.name.frame().size.height + ABOVE
    }
}
