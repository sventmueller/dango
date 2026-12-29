//! What a server lets another one do. Whatever no grant names is refused, and a claim only ever takes away.

use crate::wire::{Claim, Right, ServerGrant};

/// Whether another server may give work to a Mac, and its automations orders that nobody is asked about. It waits for
/// two weeks of use of the rest; this is the one place that lets it out.
pub const SHIPS_UNWATCHED_WORK: bool = false;

/// The rights a server can grant, one on a Mac or not, with work nobody watches let out or not.
pub fn grantable(mac: bool, unwatched: bool) -> Vec<Right> {
    let mut rights = vec![Right::State];
    if !mac || unwatched {
        rights.push(Right::Work);
    }
    if unwatched {
        rights.push(Right::Orders);
    }
    rights.push(Right::Connectors);
    rights
}

/// The projects in which `grants` allow `right`, one of `grantable`, to an ask with `claim`.
pub fn projects<'a>(
    grants: &'a [ServerGrant],
    (right, grantable): (&Right, &[Right]),
    claim: Option<&Claim>,
) -> Vec<&'a str> {
    // Work that came to a server from another one gets nothing at a third.
    if claim.is_some_and(|claim| claim.from.is_some()) || !grantable.contains(right) {
        return Vec::new();
    }
    (grants.iter())
        .filter(|grant| grant.rights.contains(right))
        .filter(|grant| *right != Right::Orders || grant.rights.contains(&Right::Work))
        .map(|grant| grant.project.as_str())
        .collect()
}

/// The first right in `wanted` that is none of `grantable` and that `kept` does not hold already.
pub fn ungrantable<'a>(wanted: &'a [ServerGrant], kept: &[ServerGrant], grantable: &[Right]) -> Option<&'a Right> {
    let holds = |project: &str, right: &Right| {
        (kept.iter()).any(|grant| grant.project == project && grant.rights.contains(right))
    };
    wanted.iter().find_map(|grant| {
        (grant.rights.iter()).find(|right| !grantable.contains(right) && !holds(&grant.project, right))
    })
}

/// `grants` with each project and right once and without those that allow nothing.
pub fn tidy(grants: Vec<ServerGrant>) -> Vec<ServerGrant> {
    let mut tidied: Vec<ServerGrant> = Vec::new();
    for grant in grants {
        for right in grant.rights {
            match tidied.iter_mut().find(|known| known.project == grant.project) {
                Some(known) if known.rights.contains(&right) => {}
                Some(known) => known.rights.push(right),
                None => tidied.push(ServerGrant {
                    project: grant.project.clone(),
                    rights: vec![right],
                }),
            }
        }
    }
    tidied
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant(project: &str, rights: &[Right]) -> ServerGrant {
        ServerGrant {
            project: project.into(),
            rights: rights.to_vec(),
        }
    }

    fn later() -> Right {
        serde_json::from_str("\"later\"").unwrap()
    }

    fn all() -> Vec<Right> {
        grantable(false, true)
    }

    #[test]
    fn only_what_a_grant_names_is_allowed_and_only_what_can_be_granted() {
        let grants = [
            grant("a", &[Right::State]),
            grant("b", &[Right::Work, Right::Connectors]),
            grant("c", &[later(), Right::State]),
        ];
        let allowed = |right: &Right, grantable: &[Right]| projects(&grants, (right, grantable), None).join(" ");
        assert_eq!(allowed(&Right::State, &all()), "a c");
        assert_eq!(allowed(&Right::Work, &all()), "b");
        assert_eq!(
            allowed(&Right::Work, &grantable(true, false)),
            "",
            "kept, but not let out on a Mac"
        );
        assert_eq!(allowed(&later(), &all()), "");
        assert!(projects(&[], (&Right::State, &all()), None).is_empty());
    }

    #[test]
    fn work_nobody_watches_is_off_as_shipped_and_everything_can_be_granted_once_it_is_let_out() {
        let shipped = |mac| grantable(mac, SHIPS_UNWATCHED_WORK);
        assert_eq!(shipped(true), [Right::State, Right::Connectors]);
        assert_eq!(shipped(false), [Right::State, Right::Work, Right::Connectors]);
        for mac in [true, false] {
            assert_eq!(grantable(mac, true).len(), 4);
        }
    }

    #[test]
    fn orders_without_a_question_need_the_right_to_give_work_too() {
        let grants = [grant("a", &[Right::Orders]), grant("b", &[Right::Orders, Right::Work])];
        assert_eq!(projects(&grants, (&Right::Orders, &all()), None), ["b"]);
    }

    #[test]
    fn a_claim_takes_rights_away_and_never_adds_any() {
        let grants = [grant("a", &[Right::State])];
        let own = Claim {
            by: "b, with every right".into(),
            ..Claim::default()
        };
        assert_eq!(projects(&grants, (&Right::State, &all()), Some(&own)), ["a"]);
        assert!(projects(&grants, (&Right::Work, &all()), Some(&own)).is_empty());
        let passed_on = Claim {
            from: Some("a third".into()),
            ..own
        };
        assert!(projects(&grants, (&Right::State, &all()), Some(&passed_on)).is_empty());
    }

    #[test]
    fn a_right_that_cannot_be_granted_yet_is_found_unless_it_is_kept_already() {
        let kept = [grant("a", &[later()])];
        let mac = grantable(true, false);
        assert_eq!(ungrantable(&[grant("a", &[Right::State, later()])], &kept, &mac), None);
        assert_eq!(ungrantable(&[grant("b", &[later()])], &kept, &mac), Some(&later()));
        assert_eq!(
            ungrantable(&[grant("a", &[Right::Work])], &kept, &mac),
            Some(&Right::Work)
        );
    }

    #[test]
    fn grants_are_kept_once_and_a_right_of_a_later_version_survives() {
        let tidied = tidy(vec![
            grant("a", &[Right::State, Right::State]),
            grant("b", &[]),
            grant("a", &[later()]),
        ]);
        assert_eq!(tidied, [grant("a", &[Right::State, later()])]);
        let text = serde_json::to_string(&tidied).unwrap();
        assert_eq!(serde_json::from_str::<Vec<ServerGrant>>(&text).unwrap(), tidied);
    }
}
