//! What the Containers panel decides without AppKit (E98): whether Docker answers, which command applies to a row, the
//! tags of the Containers menu and the tree of the rows.

use std::rc::Rc;

use ide_core::explain::Explained;
use ide_docker::board::{Board, Node, Row, Section};
use ide_ui_common::panel::Levels;
use splat_i18n::{t, tf};

/// The Docker a row was read from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Origin {
    pub(crate) server: Option<String>,
    pub(crate) context: String,
}

impl Origin {
    /// What a question names it: the context, on a server with the server's name.
    pub(crate) fn name(&self) -> String {
        match &self.server {
            Some(server) => format!("{} ({server})", self.context),
            None => self.context.clone(),
        }
    }
}

/// Whether Docker can be used, as the panel shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Reach {
    /// Not looked yet.
    #[default]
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

/// What the user confirms before something of Docker goes for good, and the command that then runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Question {
    pub(crate) message: String,
    pub(crate) info: &'static str,
    pub(crate) action: &'static str,
    pub(crate) command: ide_docker::Command,
}

/// The question before the container, image or volume `node` of `origin` is deleted, `board` naming the container; none
/// for what cannot be deleted.
pub(crate) fn removal(origin: &Origin, board: &Board, node: &Node) -> Option<Question> {
    let context = &origin.context;
    let (name, info, command) = match node {
        Node::Container(id) => (
            name_of(board, id),
            t("Der Container wird entfernt; was er außerhalb von Volumes gespeichert hat, geht verloren."),
            ide_docker::container(context, ide_docker::Action::Remove, id),
        ),
        Node::Image(reference) => (
            reference.clone(),
            t("Das Image wird von diesem Docker entfernt; es lässt sich wieder holen oder bauen."),
            ide_docker::remove_image(context, reference),
        ),
        Node::Volume(name) => (
            name.clone(),
            t("Das Volume und alle Daten darin werden gelöscht. Das lässt sich nicht rückgängig machen."),
            ide_docker::remove_volume(context, name),
        ),
        Node::Section(_) | Node::Project(..) => return None,
    };
    Some(Question {
        message: tf("„{}“ im Docker-Kontext „{}“ löschen?", &[&name, &origin.name()]),
        info,
        action: t("Löschen"),
        command,
    })
}

/// The question before `docker system prune` runs in the context of `origin`.
pub(crate) fn pruning(origin: &Origin) -> Question {
    Question {
        message: tf("Ungenutzte Docker-Daten in „{}“ aufräumen?", &[&origin.name()]),
        info: t(
            "Gelöscht werden gestoppte Container, ungenutzte Netzwerke, Images ohne Namen und der Build-Cache. Volumes bleiben.",
        ),
        action: t("Aufräumen"),
        command: ide_docker::prune(&origin.context),
    }
}

/// Why parts of the last read of Docker gave nothing; the board keeps what it had of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Unread {
    pub(crate) contexts: Option<String>,
    pub(crate) containers: Option<String>,
    pub(crate) images: Option<String>,
    pub(crate) volumes: Option<String>,
}

impl Unread {
    /// Nothing of Docker could be read, for one `reason`.
    pub(crate) fn everything(reason: &str) -> Unread {
        let reason = || Some(reason.to_string());
        Unread {
            contexts: reason(),
            containers: reason(),
            images: reason(),
            volumes: reason(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        *self == Unread::default()
    }

    /// The parts with the reason each could not be read for, those of one reason together.
    fn note(&self) -> String {
        let parts = [
            (t("Docker-Kontexte"), &self.contexts),
            (section_title(Section::Containers), &self.containers),
            (section_title(Section::Images), &self.images),
            (section_title(Section::Volumes), &self.volumes),
        ];
        let mut reasons: Vec<(&str, Vec<&str>)> = Vec::new();
        for (part, reason) in parts {
            let Some(reason) = reason else { continue };
            match reasons.iter_mut().find(|(known, _)| known == reason) {
                Some((_, named)) => named.push(part),
                None => reasons.push((reason, vec![part])),
            }
        }
        if reasons.is_empty() {
            return String::new();
        }
        let mut lines =
            vec![t("Docker hat nicht alles beantwortet. Die Liste kann veraltet oder unvollständig sein.").to_string()];
        lines.extend(
            reasons
                .iter()
                .map(|(reason, named)| tf("{}: {}", &[&named.join(", "), reason])),
        );
        lines.join("\n")
    }
}

/// The three lists of a read of Docker, each with what it printed or why it gave nothing.
#[derive(Debug, Clone)]
pub(crate) struct Lists {
    pub(crate) containers: Result<String, Explained>,
    pub(crate) images: Result<String, Explained>,
    pub(crate) volumes: Result<String, Explained>,
}

impl Lists {
    /// Puts the lists that were read on `board` and leaves the others there as they are; the reasons go to `unread`.
    pub(crate) fn put_on(self, board: &mut Board, unread: &mut Unread) {
        unread.containers = take(self.containers, ide_docker::containers, &mut board.containers);
        unread.images = take(self.images, ide_docker::images, &mut board.images);
        unread.volumes = take(self.volumes, ide_docker::volumes, &mut board.volumes);
    }
}

/// Replaces `list` by what `answer` lists, or keeps it and hands back why there was no answer.
pub(crate) fn take<T>(
    answer: Result<String, Explained>,
    read: fn(&str) -> Vec<T>,
    list: &mut Vec<T>,
) -> Option<String> {
    match answer {
        Ok(output) => {
            *list = read(&output);
            None
        }
        Err(reason) => Some(reason.0),
    }
}

/// What the note under the panel's header says while Docker answers as `reach` says and left out `unread`.
pub(crate) fn note(reach: &Reach, unread: &Unread) -> String {
    match reach {
        Reach::Unknown | Reach::Ready => unread.note(),
        Reach::Missing => t("Docker ist nicht installiert. Installiere Docker Desktop oder die docker-Befehlszeile, dann zeigt dieses Panel Container, Images und Volumes.").to_string(),
        Reach::NotRunning(_) => t("Docker läuft nicht. Starte Docker; das Panel versucht es von selbst wieder.").to_string(),
        Reach::TooOld(version) => tf("Docker {} ist zu alt; das Panel braucht 24.0.6 oder neuer.", &[version]),
        Reach::WaitsForServer => t("Docker läuft auf dem Server, sobald du das erlaubst.").to_string(),
    }
}

pub(crate) fn section_title(section: Section) -> &'static str {
    match section {
        Section::Compose => t("Compose"),
        Section::Containers => t("Container"),
        Section::Images => t("Images"),
        Section::Volumes => t("Volumes"),
    }
}

/// A row of the tree by what it stands for and the Docker it was read from, so that a row of one context never passes for
/// the same name in another.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct RowKey {
    pub(crate) origin: Rc<Origin>,
    pub(crate) node: Node,
}

/// The rows of the panel's tree, a section or project before its rows.
#[derive(Default)]
pub(crate) struct Listing {
    rows: Vec<Row>,
    origin: Option<Rc<Origin>>,
    levels: Levels<RowKey>,
}

impl Listing {
    /// Takes the rows read from an origin, or none; whether they differ from the ones before.
    pub(crate) fn show(&mut self, read: Option<(&Rc<Origin>, Vec<Row>)>) -> bool {
        let (origin, rows) = match read {
            Some((origin, rows)) => (Some(origin.clone()), rows),
            None => (None, Vec::new()),
        };
        let changed = self.rows != rows || (self.origin != origin && !rows.is_empty());
        if changed {
            let keys: Vec<(usize, RowKey)> = origin
                .iter()
                .flat_map(|origin| {
                    rows.iter().map(|row| {
                        let key = RowKey {
                            origin: origin.clone(),
                            node: row.node.clone(),
                        };
                        (row.level, key)
                    })
                })
                .collect();
            self.levels = Levels::of(keys.iter().map(|(level, key)| (*level, key)));
            self.rows = rows;
        }
        self.origin = origin;
        changed
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The key of the first row labelled `label`.
    #[cfg(feature = "selftest")]
    pub(crate) fn labelled(&self, label: &str) -> Option<RowKey> {
        let row = self.rows.iter().find(|row| row.label == label)?;
        Some(RowKey {
            origin: self.origin.clone()?,
            node: row.node.clone(),
        })
    }

    /// The row of `key`, the first one if the list has it twice.
    pub(crate) fn row(&self, key: &RowKey) -> Option<&Row> {
        self.rows.get(self.levels.position(key)?)
    }

    /// The rows one level under `parent`, or the sections for none.
    pub(crate) fn children(&self, parent: Option<&RowKey>) -> &[RowKey] {
        self.levels.children(parent)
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
        let read = Unread::default();
        assert!(note(&Reach::Ready, &read).is_empty() && note(&Reach::Unknown, &read).is_empty());
        for reach in [
            Reach::Missing,
            Reach::NotRunning("refused".into()),
            Reach::WaitsForServer,
        ] {
            assert!(!note(&reach, &read).is_empty(), "{reach:?}");
        }
        assert!(note(&Reach::TooOld("20.10.1".into()), &read).contains("20.10.1"));
    }

    #[test]
    fn a_list_that_could_not_be_read_stays_and_the_note_says_why() {
        let mut board = board(ide_docker::ContainerState::Running, false);
        let mut unread = Unread::default();
        Lists {
            containers: Err(Explained("too slow".into())),
            images: Err(Explained("too slow".into())),
            volumes: Ok(String::new()),
        }
        .put_on(&mut board, &mut unread);
        assert_eq!(board.containers.len(), 1, "what was read before stays");
        assert!(board.images.is_empty() && board.volumes.is_empty());
        assert_eq!((unread.images.as_deref(), &unread.volumes), (Some("too slow"), &None));
        let said = note(&Reach::Ready, &unread);
        assert_eq!(said.matches("too slow").count(), 1, "one reason is said once: {said}");
        assert!(said.contains(section_title(Section::Images)) && !said.contains(section_title(Section::Volumes)));

        Lists {
            containers: Ok(String::new()),
            images: Ok(String::new()),
            volumes: Ok(String::new()),
        }
        .put_on(&mut board, &mut unread);
        assert!(
            board.containers.is_empty() && unread.is_empty(),
            "an answer without rows is an empty list"
        );
        assert!(note(&Reach::Ready, &unread).is_empty());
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
    fn the_listing_finds_each_row_and_tells_whether_a_read_changed_it() {
        let row = |level: usize, node: Node, detail: &str| Row {
            level,
            label: String::new(),
            detail: detail.into(),
            look: Look::Plain,
            node,
        };
        let origin = |context: &str| {
            Rc::new(Origin {
                server: None,
                context: context.into(),
            })
        };
        let (here, there) = (origin("desktop"), origin("production"));
        let key = |origin: &Rc<Origin>, node: Node| RowKey {
            origin: origin.clone(),
            node,
        };
        let project = Node::Project("p".into(), None);
        let container = Node::Container("a".into());
        let rows = |age: &str| {
            vec![
                row(0, Node::Section(Section::Compose), ""),
                row(1, project.clone(), ""),
                row(2, container.clone(), age),
            ]
        };
        let mut listing = Listing::default();
        assert!(listing.show(Some((&here, rows("1 minute")))));
        assert!(!listing.show(Some((&here, rows("1 minute")))));
        assert!(listing.show(Some((&here, rows("2 minutes")))));
        let ours = key(&here, container.clone());
        assert_eq!(listing.row(&ours).map(|r| r.detail.as_str()), Some("2 minutes"));
        assert_eq!(listing.children(None), [key(&here, Node::Section(Section::Compose))]);
        assert_eq!(
            listing.children(Some(&key(&here, project.clone()))),
            std::slice::from_ref(&ours)
        );
        assert!(
            listing.show(Some((&there, rows("2 minutes")))),
            "the same rows of another context are other rows"
        );
        assert!(listing.row(&ours).is_none());
        assert!(listing.row(&key(&there, container)).is_some());
        assert!(listing.show(None));
        assert!(listing.children(None).is_empty());
    }

    #[test]
    fn a_question_names_the_context_and_the_server_it_is_on() {
        let here = Origin {
            server: None,
            context: "production".into(),
        };
        assert_eq!(here.name(), "production");
        let there = Origin {
            server: Some("dev@build".into()),
            ..here
        };
        assert_eq!(there.name(), "production (dev@build)");
    }

    #[test]
    fn deleting_names_the_context_the_row_came_from_and_runs_there() {
        let origin = Origin {
            server: None,
            context: "production".into(),
        };
        let board = board(ide_docker::ContainerState::Running, false);
        let asked = |node: &Node| removal(&origin, &board, node);
        let volume = asked(&Node::Volume("data".into())).unwrap();
        assert!(volume.message.contains("data") && volume.message.contains("production"));
        assert_eq!(volume.command.args, ["--context", "production", "volume", "rm", "data"]);
        let container = asked(&Node::Container("c1".into())).unwrap();
        assert!(container.message.contains("web"), "a container goes by its name");
        assert_eq!(
            container.command.args,
            ["--context", "production", "rm", "--force", "c1"]
        );
        assert!(asked(&Node::Image("nginx:1".into())).is_some());
        assert_eq!(asked(&Node::Section(Section::Volumes)), None);
        let prune = pruning(&origin);
        assert!(prune.message.contains("production"));
        assert_eq!(prune.command.args[..2], ["--context", "production"]);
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
    fn every_command_has_a_title_of_its_own() {
        let titles: std::collections::HashSet<_> = COMMANDS.into_iter().map(Command::title).collect();
        assert_eq!(titles.len(), COMMANDS.len());
    }
}
