//! The threads and orders of all visible projects on one page (docs/phase-43.md, E622).

use ide_central::model::tasks::page as grouped;
use ide_central::model::{Page as Groups, Tone};
use ide_central::wire::{Call, Tasks};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};

use super::page::{Ask, At, Body, Nothing, Page, entry};
use super::{areas, cells, now, written};
use crate::appearance::agent_name;
use crate::hub_model::pages::Area;
use crate::hub_model::rows::look;
use crate::list::{ListController, Row, Section};
use splat_i18n::t;

struct All;

pub(super) fn page(mtm: MainThreadMarker, at: &At) -> Retained<ListController> {
    Page::open(mtm, Area::Tasks.title(), at, All).1
}

impl Body for All {
    type What = Tasks;

    fn asks(&self) -> Ask<Tasks> {
        Box::new(|asker| asker.read(&Call::Tasks {}))
    }

    fn sections(&self, page: &Page<All>, tasks: &Tasks, list: &ListController) -> Vec<Section> {
        let mtm = list.mtm();
        let Groups::Groups(groups) = grouped(Some(tasks), |agent| agent_name(agent).to_string()) else {
            return Vec::new();
        };
        let row = |line: ide_central::model::Line| {
            let mut below = line.below(now(), written);
            if !line.detail.is_empty() && line.tone != Tone::Quiet {
                below = format!("{}\n{below}", line.detail);
            }
            let tint = cells::colour(look(line.tone));
            let content = entry(mtm, (line.symbol, &tint), &line.title, &below);
            let (at, place) = (page.at.clone(), line.place);
            Row {
                opens: true,
                ..Row::tapped(content, move |list| areas::go(list, &at, &place))
            }
        };
        let section = |group: ide_central::model::Group| Section {
            header: Some(group.kind.title().to_owned()),
            rows: group.lines.into_iter().map(row).collect(),
            ..Section::default()
        };
        groups.into_iter().map(section).collect()
    }

    fn nothing(&self) -> Nothing {
        let words = t("Hier stehen die Threads und Aufträge aller Projekte, die die Zentrale sieht.");
        ("checklist", t("Keine Aufgaben"), Some(words))
    }
}
