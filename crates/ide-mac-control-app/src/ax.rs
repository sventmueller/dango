//! Elements of other apps through Apple's accessibility interface.

use ide_mac_control::wire::Refused;
use std::ptr::NonNull;

use objc2_application_services::{AXCopyMultipleAttributeOptions, AXError, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{CFArray, CFBoolean, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize};

/// How long an app may take over one answer.
/// How far up [`Element::visible`] looks.
const DEEPEST: usize = 60;
/// The elements that show only what lies inside them.
const CUTTING: [&str; 3] = ["AXScrollArea", "AXWindow", "AXSheet"];
const PATIENCE: f32 = 1.5;

/// An element of another app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Element(CFRetained<AXUIElement>);

// SAFETY: An element is an immutable name of something in another process, reference counted with atomic operations;
// the calls about it are messages to that process and may come from any thread.
unsafe impl Send for Element {}
// SAFETY: As above.
unsafe impl Sync for Element {}

/// What an element says of itself, asked in one message.
#[derive(Debug, Clone, Default)]
pub(crate) struct Facts {
    pub(crate) role: String,
    pub(crate) subrole: String,
    /// The role as macOS names it to the user.
    pub(crate) called: String,
    pub(crate) label: String,
    pub(crate) value: String,
    pub(crate) enabled: bool,
    pub(crate) focused: bool,
    pub(crate) selected: bool,
    pub(crate) expanded: Option<bool>,
    pub(crate) children: Vec<Element>,
}

/// The attributes of [`Facts`], in the order they are read.
const FACTS: [&str; 13] = [
    "AXRole",
    "AXSubrole",
    "AXRoleDescription",
    "AXTitle",
    "AXDescription",
    "AXPlaceholderValue",
    "AXHelp",
    "AXValue",
    "AXEnabled",
    "AXFocused",
    "AXSelected",
    "AXExpanded",
    "AXChildren",
];

pub(crate) const SECURE: &str = "AXSecureTextField";

fn text(value: &CFType) -> Option<String> {
    if let Some(text) = value.downcast_ref::<CFString>() {
        return Some(text.to_string());
    }
    if let Some(flag) = value.downcast_ref::<CFBoolean>() {
        return Some(u8::from(flag.as_bool()).to_string());
    }
    let number = value.downcast_ref::<CFNumber>()?;
    match number.as_i64() {
        Some(whole) => Some(whole.to_string()),
        None => number.as_f64().map(|number| number.to_string()),
    }
}

fn flag(value: &CFType) -> Option<bool> {
    value.downcast_ref::<CFBoolean>().map(CFBoolean::as_bool)
}

fn elements(value: &CFType) -> Vec<Element> {
    let Some(list) = value.downcast_ref::<CFArray>() else {
        return Vec::new();
    };
    // SAFETY: The values of an accessibility array are CF objects; each is checked to be an element below.
    let list = unsafe { list.cast_unchecked::<CFType>() };
    list.iter()
        .filter_map(|value| value.downcast::<AXUIElement>().ok().map(Element))
        .collect()
}

impl Element {
    pub(crate) fn app(pid: libc::pid_t) -> Element {
        let app = AXUIElement::new_application(pid);
        app.set_messaging_timeout(PATIENCE);
        Element(app)
    }

    /// The element of whatever app is uppermost at `at`, in points from the top left of the main display.
    pub(crate) fn uppermost(at: CGPoint) -> Option<Element> {
        let system = AXUIElement::new_system_wide();
        system.set_messaging_timeout(PATIENCE);
        Element(system).at(at)
    }

    /// The element of this app at `at`.
    pub(crate) fn at(&self, at: CGPoint) -> Option<Element> {
        let mut found: *const AXUIElement = std::ptr::null();
        #[expect(clippy::cast_possible_truncation, reason = "a place on a screen fits")]
        // SAFETY: `found` is a valid out-parameter; a returned element is owned by the caller.
        let error = unsafe { (self.0).copy_element_at_position(at.x as f32, at.y as f32, NonNull::from(&mut found)) };
        let found = NonNull::new(found.cast_mut())?;
        // SAFETY: The call returned a reference that is the caller's.
        (error == AXError::Success).then(|| Element(unsafe { CFRetained::from_raw(found) }))
    }

    fn attribute(&self, name: &str) -> Option<CFRetained<CFType>> {
        let mut value: *const CFType = std::ptr::null();
        // SAFETY: `value` is a valid out-parameter; a returned value is owned by the caller.
        let error = unsafe { (self.0).copy_attribute_value(&CFString::from_str(name), NonNull::from(&mut value)) };
        let value = NonNull::new(value.cast_mut())?;
        // SAFETY: The call returned a reference that is the caller's.
        (error == AXError::Success).then(|| unsafe { CFRetained::from_raw(value) })
    }

    pub(crate) fn element(&self, name: &str) -> Option<Element> {
        self.attribute(name)?.downcast::<AXUIElement>().ok().map(Element)
    }

    pub(crate) fn list(&self, name: &str) -> Vec<Element> {
        self.attribute(name).map(|value| elements(&value)).unwrap_or_default()
    }

    pub(crate) fn text(&self, name: &str) -> String {
        self.attribute(name).and_then(|value| text(&value)).unwrap_or_default()
    }

    /// What it says of itself; none for one that is gone or does not answer.
    pub(crate) fn facts(&self) -> Option<Facts> {
        let names: Vec<CFRetained<CFString>> = FACTS.iter().map(|name| CFString::from_str(name)).collect();
        let names = CFArray::from_retained_objects(&names);
        let mut values: *const CFArray = std::ptr::null();
        // SAFETY: An array of names and a valid out-parameter; without the option to stop, each missing value is an
        // `AXValue` of an error.
        let error = unsafe {
            (self.0).copy_multiple_attribute_values(
                names.as_opaque(),
                AXCopyMultipleAttributeOptions(0),
                NonNull::from(&mut values),
            )
        };
        let values = NonNull::new(values.cast_mut())?;
        // SAFETY: The call returned a reference that is the caller's, to an array of CF objects.
        let values = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(CFRetained::from_raw(values)) };
        if error != AXError::Success {
            return None;
        }
        let mut facts = Facts {
            enabled: true,
            ..Facts::default()
        };
        for (name, value) in FACTS.iter().zip(values.iter()) {
            let said = || text(&value).unwrap_or_default();
            match *name {
                "AXRole" => facts.role = said(),
                "AXSubrole" => facts.subrole = said(),
                "AXRoleDescription" => facts.called = said(),
                "AXTitle" | "AXDescription" | "AXPlaceholderValue" | "AXHelp" if facts.label.trim().is_empty() => {
                    facts.label = said();
                }
                // What a field for a password holds does not even reach this program's own memory for longer.
                "AXValue" if facts.subrole != SECURE => facts.value = said(),
                "AXEnabled" => facts.enabled = flag(&value).unwrap_or(true),
                "AXFocused" => facts.focused = flag(&value).unwrap_or(false),
                "AXSelected" => facts.selected = flag(&value).unwrap_or(false),
                "AXExpanded" => facts.expanded = flag(&value),
                "AXChildren" => facts.children = elements(&value),
                _ => {}
            }
        }
        (!facts.role.is_empty()).then_some(facts)
    }

    pub(crate) fn actions(&self) -> Vec<String> {
        let mut names: *const CFArray = std::ptr::null();
        // SAFETY: `names` is a valid out-parameter; a returned array is owned by the caller.
        let error = unsafe { (self.0).copy_action_names(NonNull::from(&mut names)) };
        let Some(names) = NonNull::new(names.cast_mut()) else {
            return Vec::new();
        };
        // SAFETY: The call returned a reference that is the caller's, to an array of CF objects.
        let names = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(CFRetained::from_raw(names)) };
        if error != AXError::Success {
            return Vec::new();
        }
        names.iter().filter_map(|name| text(&name)).collect()
    }

    /// Performs `action`. An app that opens a menu or a dialog for it answers only once that is closed, so no answer
    /// is none against it.
    pub(crate) fn perform(&self, action: &str) -> Result<(), AXError> {
        match self.0.perform_action(&CFString::from_str(action)) {
            AXError::Success | AXError::CannotComplete => Ok(()),
            error => Err(error),
        }
    }

    fn set(&self, name: &str, value: &CFType) -> bool {
        // SAFETY: An attribute of an element is set to a CF value; one it does not take is an error.
        unsafe { (self.0).set_attribute_value(&CFString::from_str(name), value) == AXError::Success }
    }

    pub(crate) fn set_text(&self, name: &str, text: &str) -> bool {
        self.set(name, &CFString::from_str(text))
    }

    pub(crate) fn set_flag(&self, name: &str, on: bool) -> bool {
        self.set(name, CFBoolean::new(on))
    }

    fn geometry<T: Default>(&self, name: &str, kind: AXValueType) -> Option<T> {
        let value = self.attribute(name)?.downcast::<AXValue>().ok()?;
        let mut out = T::default();
        // SAFETY: `out` is the value `kind` names; a value of another kind leaves it alone and says so.
        unsafe { value.value(kind, NonNull::from(&mut out).cast()) }.then_some(out)
    }

    /// Where it is, in points from the top left of the main display.
    pub(crate) fn frame(&self) -> Option<CGRect> {
        let origin: CGPoint = self.geometry("AXPosition", AXValueType::CGPoint)?;
        let size: CGSize = self.geometry("AXSize", AXValueType::CGSize)?;
        (size.width > 0.0 && size.height > 0.0).then_some(CGRect::new(origin, size))
    }

    /// The part of its frame that no element around it cuts off; covered where nothing of it shows.
    pub(crate) fn visible(&self) -> Result<CGRect, Refused> {
        let mut seen = self.frame().ok_or(Refused::Changed)?;
        let mut around = self.element("AXParent");
        for _ in 0..DEEPEST {
            let Some(outer) = around else { break };
            let role = outer.text("AXRole");
            if role == "AXApplication" {
                break;
            }
            if let Some(frame) = outer.frame().filter(|_| CUTTING.contains(&role.as_str())) {
                seen = shared(seen, frame).ok_or(Refused::Covered)?;
            }
            around = outer.element("AXParent");
        }
        Ok(seen)
    }

    /// The process it belongs to.
    pub(crate) fn pid(&self) -> Option<libc::pid_t> {
        let mut pid: libc::pid_t = 0;
        // SAFETY: `pid` is a valid out-parameter.
        let error = unsafe { self.0.pid(NonNull::from(&mut pid)) };
        (error == AXError::Success && pid > 0).then_some(pid)
    }

    /// The window in front in this app; none where it shows none.
    pub(crate) fn front_window(&self) -> Option<Element> {
        ["AXFocusedWindow", "AXMainWindow"]
            .into_iter()
            .find_map(|name| self.element(name))
            .or_else(|| self.list("AXWindows").into_iter().next())
    }
}

pub(crate) fn contains(rect: CGRect, at: CGPoint) -> bool {
    at.x >= rect.origin.x
        && at.y >= rect.origin.y
        && at.x < rect.origin.x + rect.size.width
        && at.y < rect.origin.y + rect.size.height
}

/// What both cover; none where they do not meet.
fn shared(one: CGRect, other: CGRect) -> Option<CGRect> {
    let left = one.origin.x.max(other.origin.x);
    let top = one.origin.y.max(other.origin.y);
    let right = (one.origin.x + one.size.width).min(other.origin.x + other.size.width);
    let bottom = (one.origin.y + one.size.height).min(other.origin.y + other.size.height);
    let size = CGSize::new(right - left, bottom - top);
    (size.width > 0.0 && size.height > 0.0).then_some(CGRect::new(CGPoint::new(left, top), size))
}

pub(crate) fn middle(rect: CGRect) -> CGPoint {
    CGPoint::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_list_is_met_where_it_shows() {
        let rect = |x, y, width, height| CGRect::new(CGPoint::new(x, y), CGSize::new(width, height));
        let list = rect(20.0, -500.0, 300.0, 12_000.0);
        let area = rect(20.0, 100.0, 200.0, 140.0);
        let seen = shared(list, area).unwrap();
        assert_eq!(seen, area);
        assert!(contains(area, middle(seen)));
        assert_eq!(shared(area, rect(500.0, 0.0, 10.0, 10.0)), None);
    }
}
