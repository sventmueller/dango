//! What an agent's page takes its surroundings for: the size of its window, dark or light, screen or paper, and the
//! browser it believes to run in.

use objc2::DefinedClass;
use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSView};

use super::Fault;
use super::view::AgentView;
use ide_ui_common::constant;
use ide_ui_common::util::{activate, ns};

/// The sides a page may get, in points.
const SIDES: std::ops::RangeInclusive<u64> = 200..=4000;
/// Safari's on an iPhone, for pages that look at the name of the browser.
const PHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) \
                     Version/26.0 Mobile/15E148 Safari/604.1";

/// What changes; what is `None` stays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Emulation {
    /// Gives everything back first.
    pub reset: bool,
    pub width: Option<u64>,
    pub height: Option<u64>,
    pub dark: Option<bool>,
    pub print: Option<bool>,
    pub mobile: Option<bool>,
    pub user_agent: Option<String>,
}

impl Emulation {
    /// The size it gives the page, or why it cannot.
    fn size(&self) -> Result<Option<(u64, u64)>, Fault> {
        match (self.width, self.height) {
            (None, None) => Ok(None),
            (Some(width), Some(height)) if SIDES.contains(&width) && SIDES.contains(&height) => {
                Ok(Some((width, height)))
            }
            (Some(_), Some(_)) => Err(Fault::Page(format!(
                "width and height must be from {} to {}",
                SIDES.start(),
                SIDES.end()
            ))),
            _ => Err(Fault::Page("give both width and height".to_string())),
        }
    }
}

impl AgentView {
    /// Follows `asked`; what the page takes itself for then, or why nothing changed.
    pub(super) fn emulate(&self, asked: &Emulation) -> Result<String, Fault> {
        let size = asked.size()?;
        let web = self.web();
        if asked.reset {
            self.resize(None);
            self.ivars().room.size.set(None);
            web.setAppearance(None);
            // SAFETY: Plain properties; without a value WebKit takes its own.
            unsafe {
                web.setMediaType(None);
                web.setCustomUserAgent(None);
            }
        }
        if let Some((width, height)) = size {
            #[expect(clippy::cast_precision_loss, reason = "at most 4000")]
            let size = (width as f64, height as f64);
            self.ivars().room.size.set(Some(size));
            self.resize(Some(size));
        }
        if let Some(dark) = asked.dark {
            let name = if dark {
                constant!(objc2_app_kit::NSAppearanceNameDarkAqua)
            } else {
                constant!(objc2_app_kit::NSAppearanceNameAqua)
            };
            web.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
        }
        let agent = match (&asked.user_agent, asked.mobile) {
            (Some(name), _) => Some(Some(name.as_str())),
            (None, Some(mobile)) => Some(mobile.then_some(PHONE)),
            (None, None) => None,
        };
        // SAFETY: Plain properties; without a value WebKit takes its own.
        unsafe {
            if let Some(print) = asked.print {
                web.setMediaType(print.then(|| ns("print")).as_deref());
            }
            if let Some(agent) = agent {
                web.setCustomUserAgent(agent.map(ns).as_deref());
            }
        }
        let frame = web.frame().size;
        let reload = if agent.is_some() {
            " Reload the page for its server to see the other browser."
        } else {
            ""
        };
        Ok(format!(
            "The page is {} by {} pixels.{reload}",
            frame.width, frame.height
        ))
    }

    /// Gives the page `size`, or the room its tab has.
    pub(super) fn resize(&self, size: Option<(f64, f64)>) {
        let web: &NSView = self.web();
        let ivars = self.ivars();
        for old in ivars.room.fixed.borrow_mut().drain(..) {
            old.setActive(false);
        }
        for edge in ivars.room.edges.borrow().iter() {
            edge.setActive(size.is_none());
        }
        if let Some((width, height)) = size {
            let fixed = vec![
                web.widthAnchor().constraintEqualToConstant(width),
                web.heightAnchor().constraintEqualToConstant(height),
            ];
            activate(fixed.clone());
            *ivars.room.fixed.borrow_mut() = fixed;
        }
        self.layoutSubtreeIfNeeded();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_gets_both_sides_within_bounds_or_none() {
        let sized = |width, height| Emulation {
            width,
            height,
            ..Emulation::default()
        };
        assert_eq!(sized(Some(390), Some(844)).size(), Ok(Some((390, 844))));
        assert_eq!(sized(None, None).size(), Ok(None));
        assert!(sized(Some(390), None).size().is_err());
        assert!(sized(Some(390), Some(100_000)).size().is_err());
    }
}
