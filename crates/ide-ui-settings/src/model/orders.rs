//! The Software Factory tab's fields as their tags name them, and the edits it offers on an entry of a ranked list.

/// The tag of the order budget's field; the day's is one more.
pub const ORDER_BUDGET: isize = 100;

/// The tag of the first provider's budget field; the others follow in the order of the providers.
pub const PROVIDER_BUDGET: isize = 200;

/// A number field of the tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The limit at this index of the limits.
    Limit(usize),
    /// The budget per order.
    OrderBudget,
    /// The budget per day.
    DayBudget,
    /// The budget of the provider at this index of the providers.
    ProviderBudget(usize),
}

impl Field {
    /// The field whose tag is `tag`; `None` for a negative one.
    pub fn of_tag(tag: isize) -> Option<Field> {
        if tag >= PROVIDER_BUDGET {
            return usize::try_from(tag - PROVIDER_BUDGET).ok().map(Field::ProviderBudget);
        }
        if tag == ORDER_BUDGET {
            return Some(Field::OrderBudget);
        }
        if tag > ORDER_BUDGET {
            return Some(Field::DayBudget);
        }
        usize::try_from(tag).ok().map(Field::Limit)
    }

    /// Whether the field holds dollars rather than a count.
    pub fn is_budget(self) -> bool {
        !matches!(self, Field::Limit(_))
    }
}

/// A limit as typed: a whole number from 1.
pub fn limit_value(text: &str) -> Option<u64> {
    text.trim().parse::<u64>().ok().filter(|value| *value > 0)
}

/// Which of remove, up and down do something to the entry selected at `at` of a list of `count` entries; `entry` is
/// whether there is one there.
pub fn edits(entry: bool, at: Option<usize>, count: usize) -> [bool; 3] {
    [
        entry,
        entry && at.is_some_and(|at| at > 0),
        entry && at.is_some_and(|at| at + 1 < count),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tag_names_the_field() {
        assert_eq!(Field::of_tag(0), Some(Field::Limit(0)));
        assert_eq!(Field::of_tag(3), Some(Field::Limit(3)));
        assert_eq!(Field::of_tag(ORDER_BUDGET), Some(Field::OrderBudget));
        assert_eq!(Field::of_tag(ORDER_BUDGET + 1), Some(Field::DayBudget));
        assert_eq!(Field::of_tag(PROVIDER_BUDGET), Some(Field::ProviderBudget(0)));
        assert_eq!(Field::of_tag(PROVIDER_BUDGET + 2), Some(Field::ProviderBudget(2)));
        assert_eq!(Field::of_tag(-1), None);
    }

    #[test]
    fn only_the_limits_hold_counts() {
        assert!(!Field::Limit(0).is_budget());
        assert!(Field::OrderBudget.is_budget());
        assert!(Field::DayBudget.is_budget());
        assert!(Field::ProviderBudget(1).is_budget());
    }

    #[test]
    fn a_limit_is_a_whole_number_from_one() {
        assert_eq!(limit_value(" 3 "), Some(3));
        assert_eq!(limit_value("0"), None);
        assert_eq!(limit_value("-2"), None);
        assert_eq!(limit_value("2.5"), None);
        assert_eq!(limit_value(""), None);
    }

    #[test]
    fn the_ends_of_the_list_cannot_move_further() {
        assert_eq!(edits(true, Some(0), 3), [true, false, true]);
        assert_eq!(edits(true, Some(1), 3), [true, true, true]);
        assert_eq!(edits(true, Some(2), 3), [true, true, false]);
        assert_eq!(edits(true, Some(0), 1), [true, false, false]);
    }

    #[test]
    fn without_an_entry_nothing_is_offered() {
        assert_eq!(edits(false, None, 3), [false; 3]);
        assert_eq!(edits(false, Some(1), 3), [false; 3]);
    }
}
