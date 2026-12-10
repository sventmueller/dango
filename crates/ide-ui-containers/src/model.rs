//! What the Containers panel decides without AppKit (E98): whether Docker answers, which command applies to a row, the
//! tags of the Containers menu and the tree of the rows.

use std::collections::HashMap;

use ide_docker::board::{Board, Node, Row, Section};
use splat_i18n::t;

/// Whether Docker can be used, as the panel shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reach {
    /// Not looked yet.
    Unknown,
    /// No `docker` on the login shell's PATH.
    Missing,
    /// The daemon does not answer; the reason.
    NotRunning(String),
    /// The server is older than 24.0.6, whose events are no JSON (A10).
    TooOld(String),
    /// It answers.
    Ready,
    /// A remote workspace's Docker, which waits until the user lets the workspace run programs on its server (E209).
    WaitsForServer,
}

/// What the panel and the Containers menu can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Start,
    Stop,
    Restart,
    Logs,
    Shell,
    OpenPort,
    Remove,
    Up,
    Down,
    Pull,
    Prune,
    Refresh,
}

pub(crate) const COMMANDS: [Command; 12] = [
    Command::Start,
    Command::Stop,
    Command::Restart,
    Command::Logs,
    Command::Shell,
    Command::OpenPort,
    Command::Remove,
    Command::Up,
    Command::Down,
    Command::Pull,
    Command::Prune,
    Command::Refresh,
];

impl Command {
    pub(crate) fn tag(self) -> isize {
        COMMANDS
            .iter()
            .position(|c| *c == self)
            .and_then(|p| isize::try_from(p + 1).ok())
            .unwrap_or(0)
    }

    pub(crate) fn from_tag(tag: isize) -> Option<Command> {
        COMMANDS.get(usize::try_from(tag).ok()?.checked_sub(1)?).copied()
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Command::Start => t("Starten"),
            Command::Stop => t("Stoppen"),
            Command::Restart => t("Neu starten"),
            Command::Logs => t("Logs anzeigen"),
            Command::Shell => t("Shell öffnen"),
            Command::OpenPort => t("Port im Browser öffnen"),
            Command::Remove => t("Löschen …"),
            Command::Up => t("Compose: Starten (up)"),
            Command::Down => t("Compose: Beenden (down)"),
            Command::Pull => t("Compose: Images holen (pull)"),
            Command::Prune => t("Ungenutztes aufräumen …"),
            Command::Refresh => t("Aktualisieren"),
        }
    }

    /// Whether it applies to `row`, which may be no row, while Docker answers as `reach` says and lists `board`, in
    /// a folder that is `trusted` or not.
    pub(crate) fn applies_to(self, reach: &Reach, board: &Board, trusted: bool, row: Option<&Row>) -> bool {
        if *reach == Reach::Missing {
            return false;
        }
        let ready = *reach == Reach::Ready;
        let container = match row.map(|r| &r.node) {
            Some(Node::Container(id)) => board.container(id),
            _ => None,
        };
        let running = container.is_some_and(ide_docker::Container::running);
        let file = matches!(row.map(|r| &r.node), Some(Node::Project(_, Some(_))));
        match self {
            Command::Start => ready && container.is_some() && !running,
            Command::Stop | Command::Restart | Command::Shell => ready && running,
            Command::Logs => ready && container.is_some(),
            Command::OpenPort => ready && running && container.and_then(ide_docker::Container::url).is_some(),
            Command::Remove => {
                ready
                    && matches!(
                        row.map(|r| &r.node),
                        Some(Node::Container(_) | Node::Image(_) | Node::Volume(_))
                    )
            }
            Command::Up | Command::Down | Command::Pull => ready && file && trusted,
            Command::Prune => ready,
            Command::Refresh => true,
        }
    }
}

/// The name of the container `id` on `board`, or its id while the board does not list it.
pub(crate) fn name_of(board: &Board, id: &str) -> String {
    board.container(id).map_or_else(|| id.to_string(), |c| c.name.clone())
}

/// What the note under the panel's header says while Docker answers as `reach` says.
pub(crate) fn note(reach: &Reach) -> String {
    match reach {
        Reach::Unknown | Reach::Ready => String::new(),
        Reach::Missing => t("Docker ist nicht installiert. Installiere Docker Desktop oder die docker-Befehlszeile, dann zeigt dieses Panel Container, Images und Volumes.").to_string(),
        Reach::NotRunning(_) => t("Docker läuft nicht. Starte Docker; das Panel versucht es von selbst wieder.").to_string(),
        Reach::TooOld(version) => splat_i18n::tf("Docker {} ist zu alt; das Panel braucht 24.0.6 oder neuer.", &[version]),
        Reach::WaitsForServer => t("Docker läuft auf dem Server, sobald du das erlaubst.").to_string(),
    }
}

/// The title of a section of the tree.
pub(crate) fn section_title(section: Section) -> &'static str {
    match section {
        Section::Compose => t("Compose"),
        Section::Containers => t("Container"),
        Section::Images => t("Images"),
        Section::Volumes => t("Volumes"),
    }
}

/// Where each row stands in the panel's rows and which rows lie one level under it.
#[derive(Default)]
pub(crate) struct Tree {
    pub(crate) index: HashMap<Node, usize>,
    /// The rows at level 0.
    pub(crate) top: Vec<usize>,
    /// The rows one level under each row, by its index.
    pub(crate) below: Vec<Vec<usize>>,
}

impl Tree {
    pub(crate) fn of(rows: &[Row]) -> Tree {
        let mut tree = Tree {
            index: HashMap::with_capacity(rows.len()),
            top: Vec::new(),
            below: vec![Vec::new(); rows.len()],
        };
        let mut open: Vec<usize> = Vec::new();
        for (at, row) in rows.iter().enumerate() {
            tree.index.entry(row.node.clone()).or_insert(at);
            while open.last().is_some_and(|&parent| rows[parent].level >= row.level) {
                open.pop();
            }
            match open.last() {
                Some(&parent) if rows[parent].level + 1 == row.level => tree.below[parent].push(at),
                Some(_) => {}
                None if row.level == 0 => tree.top.push(at),
                None => {}
            }
            open.push(at);
        }
        tree
    }
}

#[cfg(test)]
mod tests {
    use ide_docker::board::Look;

    use super::*;

    #[test]
    fn tags_round_trip() {
        for command in COMMANDS {
            assert_eq!(Command::from_tag(command.tag()), Some(command));
        }
        assert_eq!(Command::from_tag(0), None);
        assert_eq!(Command::from_tag(13), None);
    }

    fn board(state: ide_docker::ContainerState, published: bool) -> Board {
        let ports = published.then(|| ide_docker::Port {
            host_ip: "0.0.0.0".into(),
            host_port: 8080,
            container_port: 80,
            protocol: ide_docker::Protocol::Tcp,
        });
        Board {
            containers: vec![ide_docker::Container {
                id: "c1".into(),
                name: "web".into(),
                image: "nginx".into(),
                state,
                status: String::new(),
                ports: ports.into_iter().collect(),
                project: None,
                service: None,
            }],
            ..Board::default()
        }
    }

    fn row(node: Node) -> Row {
        Row {
            level: 1,
            label: String::new(),
            detail: String::new(),
            look: Look::Plain,
            node,
        }
    }

    fn applying(reach: &Reach, board: &Board, trusted: bool, row: Option<&Row>) -> Vec<Command> {
        COMMANDS
            .into_iter()
            .filter(|c| c.applies_to(reach, board, trusted, row))
            .collect()
    }

    #[test]
    fn a_stopped_container_starts_and_a_running_one_stops_shows_logs_and_opens_its_port() {
        let container = row(Node::Container("c1".into()));
        let stopped = applying(
            &Reach::Ready,
            &board(ide_docker::ContainerState::Exited, true),
            true,
            Some(&container),
        );
        assert_eq!(
            stopped,
            [
                Command::Start,
                Command::Logs,
                Command::Remove,
                Command::Prune,
                Command::Refresh
            ]
        );
        let running = applying(
            &Reach::Ready,
            &board(ide_docker::ContainerState::Running, true),
            true,
            Some(&container),
        );
        assert_eq!(
            running,
            [
                Command::Stop,
                Command::Restart,
                Command::Logs,
                Command::Shell,
                Command::OpenPort,
                Command::Remove,
                Command::Prune,
                Command::Refresh
            ]
        );
        let unpublished = applying(
            &Reach::Ready,
            &board(ide_docker::ContainerState::Running, false),
            true,
            Some(&container),
        );
        assert!(!unpublished.contains(&Command::OpenPort));
    }

    #[test]
    fn compose_runs_only_for_a_file_in_a_trusted_folder() {
        let project = row(Node::Project("app".into(), Some("compose.yaml".into())));
        let compose = [Command::Up, Command::Down, Command::Pull];
        let trusted = applying(&Reach::Ready, &Board::default(), true, Some(&project));
        assert!(compose.iter().all(|c| trusted.contains(c)));
        let untrusted = applying(&Reach::Ready, &Board::default(), false, Some(&project));
        assert!(compose.iter().all(|c| !untrusted.contains(c)));
        let without_file = row(Node::Project("app".into(), None));
        let listed = applying(&Reach::Ready, &Board::default(), true, Some(&without_file));
        assert!(compose.iter().all(|c| !listed.contains(c)));
    }

    #[test]
    fn without_docker_nothing_applies_and_without_its_daemon_only_refresh() {
        let container = row(Node::Container("c1".into()));
        let board = board(ide_docker::ContainerState::Running, true);
        assert!(applying(&Reach::Missing, &board, true, Some(&container)).is_empty());
        let not_running = Reach::NotRunning("no daemon".into());
        assert_eq!(
            applying(&not_running, &board, true, Some(&container)),
            [Command::Refresh]
        );
        assert_eq!(
            applying(&Reach::Ready, &board, true, None),
            [Command::Prune, Command::Refresh]
        );
        let section = row(Node::Section(ide_docker::board::Section::Images));
        assert_eq!(
            applying(&Reach::Ready, &board, true, Some(&section)),
            [Command::Prune, Command::Refresh]
        );
    }

    #[test]
    fn a_container_is_named_by_its_name_or_else_its_id() {
        let board = board(ide_docker::ContainerState::Running, false);
        assert_eq!(name_of(&board, "c1"), "web");
        assert_eq!(name_of(&board, "c9"), "c9");
    }

    #[test]
    fn the_note_speaks_only_while_docker_does_not_answer() {
        assert!(note(&Reach::Ready).is_empty() && note(&Reach::Unknown).is_empty());
        for reach in [
            Reach::Missing,
            Reach::NotRunning("refused".into()),
            Reach::WaitsForServer,
        ] {
            assert!(!note(&reach).is_empty(), "{reach:?}");
        }
        assert!(note(&Reach::TooOld("20.10.1".into())).contains("20.10.1"));
    }

    #[test]
    fn each_section_has_a_title_of_its_own() {
        let titles: std::collections::HashSet<_> =
            [Section::Compose, Section::Containers, Section::Images, Section::Volumes]
                .into_iter()
                .map(section_title)
                .collect();
        assert_eq!(titles.len(), 4);
    }

    #[test]
    fn the_tree_puts_each_row_under_the_nearest_row_one_level_up() {
        let row = |level: usize, node: Node| Row {
            level,
            label: String::new(),
            detail: String::new(),
            look: Look::Plain,
            node,
        };
        let rows = [
            row(0, Node::Section(Section::Compose)),
            row(1, Node::Project("p".into(), None)),
            row(2, Node::Container("a".into())),
            row(2, Node::Container("b".into())),
            row(0, Node::Section(Section::Images)),
            row(1, Node::Image("i".into())),
        ];
        let tree = Tree::of(&rows);
        assert_eq!(tree.top, [0, 4]);
        assert_eq!(tree.below[0], [1]);
        assert_eq!(tree.below[1], [2, 3]);
        assert_eq!(tree.below[4], [5]);
        assert!(tree.below[5].is_empty());
        assert_eq!(tree.index.get(&Node::Container("b".into())), Some(&3));
    }

    #[test]
    fn tags_start_at_one_so_zero_and_negatives_name_no_command() {
        assert_eq!(Command::Start.tag(), 1);
        assert_eq!(Command::Refresh.tag(), 12);
        assert_eq!(Command::from_tag(-1), None);
        assert_eq!(Command::from_tag(isize::MAX), None);
    }

    #[test]
    fn images_and_volumes_can_be_removed_but_projects_and_sections_cannot() {
        let board = Board::default();
        for node in [Node::Image("nginx".into()), Node::Volume("data".into())] {
            assert_eq!(
                applying(&Reach::Ready, &board, false, Some(&row(node))),
                [Command::Remove, Command::Prune, Command::Refresh]
            );
        }
        let project = row(Node::Project("app".into(), None));
        assert!(!Command::Remove.applies_to(&Reach::Ready, &board, true, Some(&project)));
    }

    #[test]
    fn a_container_the_board_no_longer_lists_offers_only_removal() {
        let gone = row(Node::Container("c9".into()));
        let board = board(ide_docker::ContainerState::Running, true);
        assert_eq!(
            applying(&Reach::Ready, &board, true, Some(&gone)),
            [Command::Remove, Command::Prune, Command::Refresh]
        );
    }

    #[test]
    fn until_docker_answers_only_refresh_applies_whatever_the_reason() {
        let container = row(Node::Container("c1".into()));
        let board = board(ide_docker::ContainerState::Exited, true);
        for reach in [Reach::Unknown, Reach::TooOld("20.10".into()), Reach::WaitsForServer] {
            assert_eq!(
                applying(&reach, &board, true, Some(&container)),
                [Command::Refresh],
                "{reach:?}"
            );
        }
    }

    #[test]
    fn compose_commands_ignore_the_trust_of_a_folder_while_docker_is_away() {
        let project = row(Node::Project("app".into(), Some("compose.yaml".into())));
        let not_running = Reach::NotRunning("refused".into());
        assert!(!Command::Up.applies_to(&not_running, &Board::default(), true, Some(&project)));
        assert!(!Command::Start.applies_to(&Reach::Ready, &Board::default(), true, Some(&project)));
    }

    #[test]
    fn the_tree_leaves_out_rows_that_skip_a_level_or_have_no_parent() {
        let row = |level: usize, node: Node| Row {
            level,
            label: String::new(),
            detail: String::new(),
            look: Look::Plain,
            node,
        };
        let rows = [
            row(1, Node::Image("orphan".into())),
            row(0, Node::Section(Section::Containers)),
            row(2, Node::Container("deep".into())),
            row(1, Node::Container("a".into())),
        ];
        let tree = Tree::of(&rows);
        assert_eq!(tree.top, [1]);
        assert_eq!(tree.below[1], [3]);
        assert!(tree.below[2].is_empty());
        assert_eq!(tree.index.len(), 4);
    }

    #[test]
    fn a_node_listed_twice_is_found_at_its_first_row() {
        let row = |level: usize, node: Node| Row {
            level,
            label: String::new(),
            detail: String::new(),
            look: Look::Plain,
            node,
        };
        let rows = [
            row(0, Node::Section(Section::Compose)),
            row(1, Node::Container("a".into())),
            row(0, Node::Section(Section::Containers)),
            row(1, Node::Container("a".into())),
        ];
        let tree = Tree::of(&rows);
        assert_eq!(tree.index.get(&Node::Container("a".into())), Some(&1));
        assert_eq!(tree.below[2], [3]);
        assert!(Tree::of(&[]).top.is_empty());
    }

    #[test]
    fn every_command_has_a_title_of_its_own() {
        let titles: std::collections::HashSet<_> = COMMANDS.into_iter().map(Command::title).collect();
        assert_eq!(titles.len(), COMMANDS.len());
    }
}
