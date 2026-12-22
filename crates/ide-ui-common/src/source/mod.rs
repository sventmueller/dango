//! Data sources and delegates of table and outline views made of closures over the object whose rows they show, so
//! that object implements no protocol methods of its own: [`TableRows`] for a table, [`OutlineRows`] for an outline.
//!
//! The source answers `respondsToSelector:` only for the callbacks it was given, as AppKit behaves differently once a
//! delegate implements some of them, such as `tableView:heightOfRow:`. It holds its owner weakly and the view keeps
//! it, so a view outliving its owner shows no rows.

mod outline;
mod table;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{ClassType, DowncastTarget, Message};

pub use outline::{OutlineRows, OutlineSource};
pub use table::{TableRows, TableSource};

/// The owner a source shows the rows of, as its own class.
fn owner_as<O: DowncastTarget>(owner: Option<Retained<AnyObject>>) -> Option<Retained<O>> {
    owner?.downcast::<O>().ok()
}

/// `owner` as an object of any class.
fn any<T: ClassType + 'static>(owner: Retained<T>) -> Retained<AnyObject> {
    owner.into()
}

/// Has `view` keep `source` for as long as it lives, as it holds its data source and delegate weakly.
fn keep(view: &impl Message, source: &impl Message) {
    static KEY: u8 = 0;
    let view: *const _ = view;
    let source: *const _ = source;
    // SAFETY: `view` and `source` are Objective-C objects; the key is the address of a static, and the retaining
    // policy has the view keep the source and release one it replaces.
    unsafe {
        objc2::ffi::objc_setAssociatedObject(
            view.cast_mut().cast::<AnyObject>(),
            (&raw const KEY).cast(),
            source.cast_mut().cast::<AnyObject>(),
            objc2::ffi::OBJC_ASSOCIATION_RETAIN_NONATOMIC,
        );
    }
}
