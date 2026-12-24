//! The installed font families a terminal can use.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSFontManager, NSFontTraitMask};
use objc2_foundation::NSNumber;

/// The system's monospaced family, which the font manager does not list.
const SYSTEM_MONO: &str = "SF Mono";

/// The families with a face of fixed width, sorted. It asks the font manager for every face, so a menu asks once.
pub fn monospaced_families(mtm: MainThreadMarker) -> Vec<String> {
    let manager = NSFontManager::sharedFontManager(mtm);
    let mut families: Vec<String> = manager
        .availableFontFamilies()
        .iter()
        .filter(|family| !family.to_string().starts_with('.'))
        .filter(|family| {
            // Each member is [PostScript name, style, weight, traits].
            manager.availableMembersOfFontFamily(family).is_some_and(|members| {
                members.iter().any(|member| {
                    member
                        .iter()
                        .nth(3)
                        .and_then(|traits| traits.downcast::<NSNumber>().ok())
                        .is_some_and(|traits| {
                            traits.unsignedIntegerValue() & NSFontTraitMask::FixedPitchFontMask.0 != 0
                        })
                })
            })
        })
        .map(|family| family.to_string())
        .collect();
    if !families.iter().any(|family| family == SYSTEM_MONO) {
        families.push(SYSTEM_MONO.into());
    }
    families.sort_by_key(|family| family.to_lowercase());
    families.dedup();
    families
}
