use ide_docker::board::Node;
use proptest::prelude::*;

use super::*;

const CONTEXTS: [&str; 3] = ["desktop", "production", "staging"];

fn contexts() -> Vec<ide_docker::Context> {
    let line = |name: &str| format!("{{\"Name\":\"{name}\",\"Current\":{}}}", name == CONTEXTS[0]);
    ide_docker::contexts(&CONTEXTS.map(line).join("\n"))
}

/// `docker ps` in `context`, whose one container bears its name.
fn containers(context: &str) -> String {
    format!("{{\"ID\":\"{context}\",\"Names\":\"{context}\",\"State\":\"running\"}}")
}

/// What a read for `chosen` finds while Docker answers as `reach` says, its images left out where it is `partial`.
fn found(chosen: Option<&str>, reach: Reach, partial: bool) -> Read {
    let contexts = contexts();
    let context = context_of(chosen, &contexts);
    let lists = (reach == Reach::Ready).then(|| Lists {
        containers: Ok(containers(&context)),
        images: if partial {
            Err(Explained("too slow".into()))
        } else {
            Ok(String::new())
        },
        volumes: Ok(String::new()),
    });
    Read {
        contexts,
        unread_contexts: None,
        context,
        reach,
        lists,
        files: Vec::new(),
    }
}

fn here(shown: bool) -> Now {
    Now {
        server: None,
        allowed: true,
        shown,
    }
}

fn read_in(steps: &[Step]) -> Option<Ticket<Source>> {
    steps.iter().find_map(|step| match step {
        Step::Read(ticket) => Some(ticket.clone()),
        _ => None,
    })
}

fn ages_read_in(steps: &[Step]) -> Option<Ticket<Source>> {
    steps.iter().find_map(|step| match step {
        Step::ReadContainers(ticket, _) => Some(ticket.clone()),
        _ => None,
    })
}

fn watch_in(steps: &[Step]) -> Option<u64> {
    steps.iter().find_map(|step| match step {
        Step::Watch { watch, .. } => Some(*watch),
        _ => None,
    })
}

fn timer_in(steps: &[Step], wanted: fn(&Timer) -> bool) -> Option<(Duration, Timer)> {
    steps.iter().find_map(|step| match step {
        Step::After(wait, timer) if wanted(timer) => Some((*wait, *timer)),
        _ => None,
    })
}

fn retry_in(steps: &[Step]) -> Option<(Duration, Timer)> {
    timer_in(steps, |timer| matches!(timer, Timer::Retry(_)))
}

fn ends(flow: &mut Flow, ticket: Ticket<Source>, reach: Reach, now: &Now) -> Vec<Step> {
    let read = found(ticket.source().context.as_deref(), reach, false);
    flow.on(Event::Read(ticket, Ok(read)), now)
}

/// A shown panel that read its first context, with the number of its watch and what followed the read.
fn ready() -> (Flow, u64, Vec<Step>) {
    let mut flow = Flow::default();
    let ticket = read_in(&flow.on(Event::Shown, &here(true))).expect("showing reads");
    let steps = ends(&mut flow, ticket, Reach::Ready, &here(true));
    let watch = watch_in(&steps).expect("a panel that shows watches");
    (flow, watch, steps)
}

fn listed(flow: &Flow) -> Vec<String> {
    let rows = flow.rows().map(|(_, rows)| rows).unwrap_or_default();
    rows.into_iter()
        .filter_map(|row| match row.node {
            Node::Container(id) => Some(id),
            _ => None,
        })
        .collect()
}

#[test]
fn the_first_read_takes_the_users_current_context_and_starts_the_watch_and_the_ages() {
    let (flow, _, steps) = ready();
    assert_eq!(flow.context(), Some("desktop"));
    assert_eq!(flow.contexts(), CONTEXTS);
    assert_eq!(listed(&flow), ["desktop"]);
    assert!(timer_in(&steps, |timer| matches!(timer, Timer::Ages(_))).is_some());
    assert_eq!(retry_in(&steps), None);
}

#[test]
fn a_hidden_panel_reads_once_without_watching_and_opening_it_meanwhile_reads_no_second_time() {
    let mut flow = Flow::default();
    let ticket = read_in(&flow.on(Event::Preload, &here(false))).unwrap();
    let steps = ends(&mut flow, ticket, Reach::Ready, &here(false));
    assert_eq!(steps, [Step::Show]);
    assert!(read_in(&flow.on(Event::Shown, &here(true))).is_some());

    let mut flow = Flow::default();
    let ticket = read_in(&flow.on(Event::Preload, &here(false))).unwrap();
    assert_eq!(flow.on(Event::Shown, &here(true)), []);
    let steps = ends(&mut flow, ticket, Reach::Ready, &here(true));
    assert!(watch_in(&steps).is_some() && read_in(&steps).is_none());
    assert_eq!(flow.on(Event::Preload, &here(true)), [], "it read already");
}

#[test]
fn another_context_empties_the_panel_at_once_and_a_late_answer_of_the_old_one_is_dropped() {
    let (mut flow, watch, _) = ready();
    let old = flow.origin().unwrap().clone();
    let late = read_in(&flow.on(Event::Refresh, &here(true))).unwrap();
    let steps = flow.on(Event::Chosen("production".into()), &here(true));
    assert_eq!(steps[0], Step::StopWatching);
    assert!(flow.rows().is_none() && flow.board().containers.is_empty());
    assert!(!flow.is_from(&old, &here(true)), "nothing runs on a row of the old one");
    let ticket = read_in(&steps).expect("the read of the old one is no hindrance");
    assert_eq!(ends(&mut flow, late, Reach::Ready, &here(true)), []);
    assert_eq!(flow.on(Event::Changed(watch), &here(true)), []);
    assert_eq!(flow.on(Event::WatchEnded(watch, String::new()), &here(true)), []);
    assert!(flow.rows().is_none());

    let steps = ends(&mut flow, ticket, Reach::NotRunning("refused".into()), &here(true));
    assert!(
        listed(&flow).is_empty(),
        "a context that does not answer shows no rows of the old one"
    );
    let (_, retry) = retry_in(&steps).unwrap();
    let ticket = read_in(&flow.on(Event::Due(retry), &here(true))).unwrap();
    let partial = found(Some("production"), Reach::Ready, true);
    flow.on(Event::Read(ticket, Ok(partial)), &here(true));
    assert_eq!(listed(&flow), ["production"]);
    assert!(flow.board().images.is_empty() && !flow.note().is_empty());
}

#[test]
fn choosing_the_context_it_reads_only_reads_again() {
    let (mut flow, _, _) = ready();
    let steps = flow.on(Event::Chosen("desktop".into()), &here(true));
    assert!(matches!(steps[..], [Step::Read(_)]));
    assert_eq!(listed(&flow), ["desktop"]);
}

#[test]
fn a_remote_workspace_that_moves_to_another_server_keeps_nothing_of_the_old_one() {
    let on = |server: &str, allowed| Now {
        server: Some(server.into()),
        allowed,
        shown: true,
    };
    let mut flow = Flow::default();
    let ticket = read_in(&flow.on(Event::Shown, &on("a", true))).unwrap();
    let watch = watch_in(&ends(&mut flow, ticket, Reach::Ready, &on("a", true))).unwrap();
    let old = flow.origin().unwrap().clone();
    assert!(flow.is_from(&old, &on("a", true)));
    assert!(
        !flow.is_from(&old, &on("b", true)),
        "even before the panel heard of the move"
    );
    assert!(!flow.is_from(&old, &on("a", false)));

    let steps = flow.on(Event::WatchEnded(watch, "closed".into()), &on("b", false));
    assert!(steps.contains(&Step::StopWatching) && read_in(&steps).is_none());
    assert_eq!(*flow.reach(), Reach::WaitsForServer);
    assert!(flow.rows().is_none() && flow.contexts().is_empty() && flow.context().is_none());
    let ticket = read_in(&flow.on(Event::Refresh, &on("b", true))).unwrap();
    ends(&mut flow, ticket, Reach::Ready, &on("b", true));
    assert_eq!(flow.origin().unwrap().server.as_deref(), Some("b"));
}

#[test]
fn steady_events_lead_to_one_read_at_a_time_and_every_read_lands() {
    let (mut flow, watch, _) = ready();
    let mut landed = 0;
    let mut running: Option<Ticket<Source>> = None;
    for _ in 0..20 {
        let steps = flow.on(Event::Changed(watch), &here(true));
        let (wait, settle) = timer_in(&steps, |timer| matches!(timer, Timer::Settle(_))).unwrap();
        assert_eq!(wait, SETTLE);
        assert_eq!(flow.on(Event::Changed(watch), &here(true)), [], "changes gather");
        let begun = read_in(&flow.on(Event::Due(settle), &here(true)));
        assert!(running.is_none() || begun.is_none(), "one read at a time");
        running = running.or(begun);
        if let Some(ticket) = running.take() {
            let steps = ends(&mut flow, ticket, Reach::Ready, &here(true));
            assert!(steps.contains(&Step::Show));
            landed += 1;
            running = read_in(&steps);
        }
    }
    assert_eq!(landed, 20);

    let ticket = running.unwrap_or_else(|| read_in(&flow.on(Event::Refresh, &here(true))).unwrap());
    let steps = flow.on(Event::Changed(watch), &here(true));
    let (_, settle) = timer_in(&steps, |timer| matches!(timer, Timer::Settle(_))).unwrap();
    assert_eq!(flow.on(Event::Due(settle), &here(true)), []);
    let steps = ends(&mut flow, ticket, Reach::Ready, &here(true));
    assert!(read_in(&steps).is_some(), "a change during a read is read after it");
}

#[test]
fn without_an_answer_the_waits_grow_until_docker_answers_and_wait_for_a_hidden_panel_to_show() {
    let mut flow = Flow::default();
    let mut ticket = read_in(&flow.on(Event::Shown, &here(true))).unwrap();
    for attempt in 0..3 {
        let steps = ends(&mut flow, ticket, Reach::NotRunning("refused".into()), &here(true));
        let (wait, retry) = retry_in(&steps).unwrap();
        assert_eq!(wait, ide_docker::backoff(attempt));
        ticket = read_in(&flow.on(Event::Due(retry), &here(true))).unwrap();
    }
    let steps = ends(&mut flow, ticket, Reach::NotRunning("refused".into()), &here(true));
    let (_, retry) = retry_in(&steps).unwrap();
    assert_eq!(flow.on(Event::Due(retry), &here(false)), []);
    assert_eq!(flow.on(Event::Due(retry), &here(true)), [], "a wait ends once");
    let ticket = read_in(&flow.on(Event::Shown, &here(true))).expect("it waited to show");
    let steps = ends(&mut flow, ticket, Reach::Ready, &here(true));
    let watch = watch_in(&steps).unwrap();
    let steps = flow.on(Event::WatchEnded(watch, "gone".into()), &here(true));
    assert_eq!(
        retry_in(&steps).unwrap().0,
        ide_docker::backoff(0),
        "an answer ends the row"
    );
    assert_eq!(*flow.reach(), Reach::NotRunning("gone".into()));
    assert_eq!(listed(&flow), ["desktop"], "the rows of the same context stay");
}

#[test]
fn a_read_before_the_retry_takes_its_place() {
    let mut flow = Flow::default();
    let ticket = read_in(&flow.on(Event::Shown, &here(true))).unwrap();
    let steps = ends(&mut flow, ticket, Reach::NotRunning(String::new()), &here(true));
    let (_, retry) = retry_in(&steps).unwrap();
    let ticket = read_in(&flow.on(Event::Refresh, &here(true))).unwrap();
    assert_eq!(flow.on(Event::Due(retry), &here(true)), []);
    let steps = ends(&mut flow, ticket, Reach::Ready, &here(true));
    assert!(read_in(&steps).is_none(), "and nothing follows it");
}

#[test]
fn a_part_that_failed_and_a_read_that_did_not_run_say_so_and_are_tried_again() {
    let mut flow = Flow::default();
    let ticket = read_in(&flow.on(Event::Shown, &here(true))).unwrap();
    let steps = flow.on(Event::Read(ticket, Err(Explained("no thread".into()))), &here(true));
    assert!(flow.note().contains("no thread"));
    let (_, retry) = retry_in(&steps).unwrap();
    let ticket = read_in(&flow.on(Event::Due(retry), &here(true))).unwrap();
    let steps = flow.on(Event::Read(ticket, Ok(found(None, Reach::Ready, true))), &here(true));
    assert!(flow.note().contains("too slow") && !flow.note().contains("no thread"));
    assert!(watch_in(&steps).is_some() && retry_in(&steps).is_some());
}

#[test]
fn without_docker_or_with_one_too_old_nothing_is_watched_or_tried_again() {
    for reach in [Reach::Missing, Reach::TooOld("20.10".into())] {
        let mut flow = Flow::default();
        let ticket = read_in(&flow.on(Event::Shown, &here(true))).unwrap();
        assert_eq!(ends(&mut flow, ticket, reach, &here(true)), [Step::Show]);
        assert!(flow.rows().is_none());
    }
}

#[test]
fn the_ages_are_read_every_minute_while_the_panel_shows_and_no_other_read_runs() {
    let (mut flow, _, steps) = ready();
    let ages = |steps: &[Step]| timer_in(steps, |timer| matches!(timer, Timer::Ages(_)));
    let (wait, timer) = ages(&steps).unwrap();
    assert_eq!(wait, AGES);
    let steps = flow.on(Event::Due(timer), &here(false));
    assert!(ages_read_in(&steps).is_none(), "a hidden panel does not poll");
    let (_, timer) = ages(&steps).expect("and looks again");
    let steps = flow.on(Event::Due(timer), &here(true));
    let ticket = ages_read_in(&steps).unwrap();
    let (_, next) = ages(&steps).unwrap();
    assert_eq!(
        flow.on(Event::Refresh, &here(true)),
        [],
        "a read of everything waits its turn"
    );
    let older = containers("desktop").replace("desktop\",\"State", "older\",\"State");
    let steps = flow.on(Event::Listed(ticket, Ok(older)), &here(true));
    assert_eq!(flow.board().containers[0].name, "older");
    assert!(read_in(&steps).is_some());
    let steps = flow.on(Event::Due(next), &here(true));
    assert!(ages_read_in(&steps).is_none(), "the read of everything brings them");
}

#[test]
fn the_ages_stop_with_docker_and_a_failed_listing_keeps_the_rows() {
    let (mut flow, watch, steps) = ready();
    let (_, timer) = timer_in(&steps, |timer| matches!(timer, Timer::Ages(_))).unwrap();
    let steps = flow.on(Event::Due(timer), &here(true));
    let ticket = ages_read_in(&steps).unwrap();
    let (_, next) = timer_in(&steps, |timer| matches!(timer, Timer::Ages(_))).unwrap();
    flow.on(Event::Listed(ticket, Err(Explained("too slow".into()))), &here(true));
    assert_eq!(listed(&flow), ["desktop"]);
    assert!(flow.note().contains("too slow"));
    flow.on(Event::WatchEnded(watch, String::new()), &here(true));
    assert_eq!(flow.on(Event::Due(next), &here(true)), []);
}

#[test]
fn closing_stops_the_watch_and_every_wait() {
    let (mut flow, _, steps) = ready();
    let (_, ages) = timer_in(&steps, |timer| matches!(timer, Timer::Ages(_))).unwrap();
    let ticket = read_in(&flow.on(Event::Refresh, &here(true))).unwrap();
    assert!(flow.on(Event::Closed, &here(true)).contains(&Step::StopWatching));
    assert_eq!(flow.on(Event::Due(ages), &here(true)), []);
    assert_eq!(ends(&mut flow, ticket, Reach::Ready, &here(true)), []);
}

#[test]
fn a_context_docker_named_later_replaces_the_default_it_was_read_without() {
    let mut flow = Flow::default();
    let ticket = read_in(&flow.on(Event::Shown, &here(true))).unwrap();
    let blind = Read {
        contexts: Vec::new(),
        unread_contexts: Some("broken".into()),
        context: context_of(None, &[]),
        ..found(None, Reach::Ready, false)
    };
    let steps = flow.on(Event::Read(ticket, Ok(blind)), &here(true));
    assert!(watch_in(&steps).is_some());
    assert_eq!(flow.context(), Some(DEFAULT));
    let (_, retry) = retry_in(&steps).unwrap();
    let ticket = read_in(&flow.on(Event::Due(retry), &here(true))).unwrap();
    let steps = ends(&mut flow, ticket, Reach::Ready, &here(true));
    let stopped = steps.iter().position(|step| *step == Step::StopWatching);
    let started = steps
        .iter()
        .position(|step| matches!(step, Step::Watch { context, .. } if context == "desktop"));
    assert!(stopped.unwrap() < started.unwrap());
    assert_eq!(listed(&flow), ["desktop"]);
}

/// One thing that happens to a panel, in any order.
#[derive(Debug, Clone)]
enum Act {
    Show,
    Hide,
    Preload,
    Refresh,
    Choose(usize),
    /// Docker reports a change.
    Change,
    /// A read ends, the one under way or one given up, as Docker answers then.
    End {
        late: bool,
        answer: usize,
    },
    /// One of the waits is over.
    Fire(usize),
    WatchEnds,
    Allow(bool),
    /// The workspace moves to this server.
    Move(u8),
}

fn acts() -> impl Strategy<Value = Vec<Act>> {
    let act = prop_oneof![
        2 => Just(Act::Show),
        1 => Just(Act::Hide),
        1 => Just(Act::Preload),
        2 => Just(Act::Refresh),
        2 => (0..CONTEXTS.len()).prop_map(Act::Choose),
        4 => Just(Act::Change),
        6 => (prop::bool::weighted(0.3), 0..5usize).prop_map(|(late, answer)| Act::End { late, answer }),
        6 => any::<usize>().prop_map(Act::Fire),
        1 => Just(Act::WatchEnds),
        1 => prop::bool::weighted(0.7).prop_map(Act::Allow),
        1 => (0..2u8).prop_map(Act::Move),
    ];
    prop::collection::vec(act, 0..80)
}

/// A panel around the flow, which checks each step as it carries it out.
struct World {
    flow: Flow,
    now: Now,
    /// The read under way, and whether it is of the containers alone.
    current: Option<(Ticket<Source>, bool)>,
    /// Reads given up whose answers may still come.
    late: Vec<(Ticket<Source>, bool)>,
    watch: Option<(u64, String)>,
    timers: Vec<Timer>,
    chosen: Option<&'static str>,
    /// A change was reported that no read followed yet.
    owed: bool,
}

impl World {
    fn new() -> World {
        World {
            flow: Flow::default(),
            now: here(false),
            current: None,
            late: Vec::new(),
            watch: None,
            timers: Vec::new(),
            chosen: None,
            owed: false,
        }
    }

    fn give_up(&mut self) {
        self.late.extend(self.current.take());
    }

    fn tell(&mut self, event: Event) -> Result<(), TestCaseError> {
        let polls = matches!(event, Event::Due(Timer::Retry(_) | Timer::Ages(_)));
        let steps = self.flow.on(event, &self.now);
        if !self.now.allowed && *self.flow.reach() == Reach::WaitsForServer {
            self.give_up();
            self.owed = false;
        }
        for step in steps {
            match step {
                Step::Read(ticket) => {
                    prop_assert!(self.current.is_none(), "two reads at once");
                    prop_assert!(self.now.shown || !polls, "a hidden panel polls");
                    self.current = Some((ticket, false));
                    self.owed = false;
                }
                Step::ReadContainers(ticket, context) => {
                    prop_assert!(self.current.is_none(), "two reads at once");
                    prop_assert!(self.now.shown, "a hidden panel polls");
                    prop_assert_eq!(Some(context.as_str()), self.flow.context());
                    self.current = Some((ticket, true));
                }
                Step::Watch { watch, context } => {
                    prop_assert!(self.watch.is_none(), "two watches at once");
                    self.watch = Some((watch, context));
                }
                Step::StopWatching => prop_assert!(self.watch.take().is_some()),
                Step::After(_, timer) => self.timers.push(timer),
                Step::Show => {}
            }
        }
        self.check()
    }

    fn check(&self) -> Result<(), TestCaseError> {
        if let Some((origin, _)) = self.flow.rows() {
            prop_assert_eq!(&origin.server, &self.now.server);
            for row in listed(&self.flow) {
                prop_assert_eq!(&row, &origin.context, "a row of another context");
                prop_assert!(self.chosen.is_none_or(|chosen| chosen == row));
            }
        }
        if let (Some((_, watched)), Some(origin)) = (&self.watch, self.flow.origin()) {
            prop_assert_eq!(watched, &origin.context);
        }
        Ok(())
    }

    fn act(&mut self, act: &Act) -> Result<(), TestCaseError> {
        match act {
            Act::Show => {
                self.now.shown = true;
                self.tell(Event::Shown)
            }
            Act::Hide => {
                self.now.shown = false;
                Ok(())
            }
            Act::Preload => self.tell(Event::Preload),
            Act::Refresh => self.tell(Event::Refresh),
            Act::Choose(context) => {
                let context = CONTEXTS[*context];
                if self.flow.reading.source().context.as_deref() != Some(context) {
                    self.give_up();
                }
                self.chosen = Some(context);
                self.tell(Event::Chosen(context.into()))
            }
            Act::Change => match self.watch.clone() {
                Some((watch, _)) => {
                    self.owed = true;
                    self.tell(Event::Changed(watch))
                }
                None => Ok(()),
            },
            Act::End { late, answer } => {
                let ended = if *late { self.late.pop() } else { self.current.take() };
                match ended {
                    Some(ended) => self.end(ended, *answer),
                    None => Ok(()),
                }
            }
            Act::Fire(which) => {
                if self.timers.is_empty() {
                    return Ok(());
                }
                let timer = self.timers.swap_remove(which % self.timers.len());
                self.tell(Event::Due(timer))
            }
            Act::WatchEnds => match self.watch.take() {
                Some((watch, _)) => self.tell(Event::WatchEnded(watch, "gone".into())),
                None => Ok(()),
            },
            Act::Allow(allowed) => {
                self.now.allowed = *allowed;
                self.tell(Event::Refresh)
            }
            Act::Move(server) => {
                let server = Some(server.to_string());
                if self.now.server != server {
                    self.give_up();
                    self.chosen = None;
                    self.now.server = server;
                }
                self.tell(Event::Refresh)
            }
        }
    }

    fn end(&mut self, (ticket, ages): (Ticket<Source>, bool), answer: usize) -> Result<(), TestCaseError> {
        let context = ticket.source().context.clone();
        if ages {
            let listed = match answer {
                0 => Err(Explained("too slow".into())),
                _ => Ok(containers(&context_of(context.as_deref(), &contexts()))),
            };
            return self.tell(Event::Listed(ticket, listed));
        }
        let reach = match answer {
            0 => Reach::NotRunning("refused".into()),
            1 => Reach::Missing,
            _ => Reach::Ready,
        };
        let read = match answer {
            2 => Err(Explained("no thread".into())),
            _ => Ok(found(context.as_deref(), reach, answer == 3)),
        };
        self.tell(Event::Read(ticket, read))
    }
}

proptest! {
    #[test]
    fn whatever_the_order_rows_reads_and_watches_belong_to_one_context(acts in acts()) {
        let mut world = World::new();
        for act in &acts {
            world.act(act)?;
        }
        // Once the reads under way ended and what waits for changes to gather is over, every change was read.
        while world.current.is_some() || world.timers.iter().any(|timer| matches!(timer, Timer::Settle(_))) {
            if let Some(ended) = world.current.take() {
                world.end(ended, 4)?;
            }
            if let Some(at) = world.timers.iter().position(|timer| matches!(timer, Timer::Settle(_))) {
                let timer = world.timers.swap_remove(at);
                world.tell(Event::Due(timer))?;
            }
        }
        prop_assert!(!world.owed, "a change no read followed");
    }
}
