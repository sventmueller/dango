//! The orders automations ask for (E598, E601) and the releases of issues (E600), for the scheduler in the server and the
//! panel: one order as the automation describes it, or one by a single agent for each released issue, never a second
//! while one of the automation is open. What needs the service answers later, and in every case.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ide_ci::{Client, Issue};
use ide_core::explain::{Explain, Explained};
use ide_factory::OrderId;
use ide_factory::options::Elsewhere;
use ide_factory::options::{Flow, NewOrder, OptionProblem, check_new_order};
use ide_factory::release::IssueRelease;
use ide_factory::workflow::IssueIntake;
use ide_factory::workflow::rules::Loosening;

use super::intake::{kept_releases, released_order};
use super::not_run::NotRun;
use super::releases::{self, Judged, Look};
use super::reply::Reply;
use super::state::Arriving;
use super::{Leitstand, forge, rules};
use crate::Host;
use crate::model::automation::{
    AutomationWork, Made, MadeOrder, NoOrder, OrderState, RecurringLine, ReleaseOutcome, ReleaseRefusal, WaitingIssue,
    WaitingIssues,
};
use crate::model::faults;

/// How many waiting issues are listed.
const LISTED: usize = 50;

/// Whether `known` names the same order of the same server as `asked`.
fn is_same(known: Option<&Elsewhere>, asked: &Elsewhere) -> bool {
    known.is_some_and(|known| known.server == asked.server && known.id == asked.id)
}

fn failed(error: &ide_ci::Error) -> String {
    faults::words(&faults::of_ci(error))
}

fn lost() -> String {
    NotRun::Lost.explain()
}

/// What a look for released issues found.
struct Found {
    /// The oldest release first.
    released: Vec<(Issue, IssueRelease)>,
    judged: Judged,
    stopped: Option<ide_ci::Error>,
}

/// The open issues of `client` that are released and that neither `taken` nor `known` names: those the user released in
/// the app and, where the intake takes a label for a release, those a maintainer labelled.
fn find_released(
    client: &Client,
    intake: Option<&IssueIntake>,
    project: &Path,
    known: &BTreeSet<String>,
    judged: Judged,
) -> Result<Found, Explained> {
    let taken = super::store::load_taken(project).map_err(|error| Explained::of(&error))?;
    let kept = kept_releases(project);
    let new = |url: &str| !taken.contains(url) && !known.contains(url);
    let mut released = Vec::new();
    let mut stopped = None;
    for (url, record) in kept.iter().filter(|(url, _)| new(url)) {
        match client.issue(record.number) {
            Ok(issue) if issue.url() == url && issue.is_open() => {
                if let Some(release) = kept.of(&issue).cloned() {
                    released.push((issue, release));
                }
            }
            Ok(_) | Err(ide_ci::Error::NotFound { .. }) => {}
            Err(error) => {
                stopped = Some(error);
                break;
            }
        }
    }
    let mut look = Look::new(client, intake, &kept, judged, ide_ci::now());
    look.stopped = stopped;
    if let Some(intake) = intake.filter(|intake| intake.label_releases && look.stopped.is_none()) {
        match client.labelled_issues(&intake.label) {
            Ok(issues) => {
                for issue in issues {
                    if look.stopped.is_some() {
                        break;
                    }
                    let seen = released.iter().any(|(other, _)| other.url() == issue.url());
                    if new(issue.url())
                        && !seen
                        && let Ok(release) = look.release_for_batch(&issue)
                    {
                        released.push((issue, release));
                    }
                }
            }
            Err(error) => look.stopped = Some(error),
        }
    }
    let (judged, stopped) = (look.judged, look.stopped);
    released.sort_by_key(|(issue, release)| (release.at, issue.number()));
    Ok(Found {
        released,
        judged,
        stopped,
    })
}

/// The open issues of `client` nobody released: with the intake's label where `intake` is confirmed, else all.
fn find_waiting(
    client: &Client,
    intake: Option<&IssueIntake>,
    project: &Path,
    known: &BTreeSet<String>,
    judged: Judged,
) -> Result<(Vec<WaitingIssue>, Judged, Option<ide_ci::Error>), ide_ci::Error> {
    let issues = match intake {
        Some(intake) => client.labelled_issues(&intake.label)?,
        None => client.open_issues()?,
    };
    // Showing an issue that was taken before does no harm, so an unreadable record only hides nothing.
    let taken = super::store::load_taken(project)
        .inspect_err(|error| ide_core::diag::report("reading the issues taken in", error))
        .unwrap_or_default();
    let kept = kept_releases(project);
    let mut look = Look::new(client, intake, &kept, judged, ide_ci::now());
    let mut waiting = Vec::new();
    for issue in issues {
        if taken.contains(issue.url()) || known.contains(issue.url()) {
            continue;
        }
        if let Err(why) = look.release(&issue) {
            waiting.push(WaitingIssue {
                number: issue.number(),
                title: issue.title().to_string(),
                url: issue.url().to_string(),
                author: issue.author().map(str::to_string),
                body: issue.body().to_string(),
                hash: ide_factory::release::state_hash(issue.title(), issue.body()),
                why,
            });
        }
        if waiting.len() == LISTED {
            break;
        }
    }
    Ok((waiting, look.judged, look.stopped))
}

/// The user's release of the issue at `url` they saw in the state `hash`, checked with its service.
fn check_click(
    client: ide_ci::Result<Client>,
    url: &str,
    hash: &str,
    at: u64,
) -> Result<(u64, IssueRelease), ReleaseRefusal> {
    let number = releases::number_of(url).ok_or(ReleaseRefusal::NotOpen)?;
    let refused = |error: ide_ci::Error| match error {
        ide_ci::Error::NotFound { .. } => ReleaseRefusal::NotOpen,
        error => ReleaseRefusal::Failed {
            message: failed(&error),
        },
    };
    let client = client.map_err(|error| ReleaseRefusal::Failed {
        message: failed(&error),
    })?;
    let issue = client.issue(number).map_err(refused)?;
    let account = releases::account(Ok(client));
    let release = releases::click(&issue, url, hash, &account, at)?;
    Ok((number, release))
}

/// What a question to the service of a folder needs from the main thread.
struct Asking {
    project: PathBuf,
    intake: Option<IssueIntake>,
    known: BTreeSet<String>,
    judged: Judged,
}

impl Leitstand {
    pub(super) fn note_arriving(&self, root: &Path, id: &OrderId, order: &NewOrder) {
        if order.automation.is_some() || order.elsewhere.is_some() {
            let arriving = Arriving {
                root: root.to_path_buf(),
                title: order.title.clone(),
                automation: order.automation.clone(),
                elsewhere: order.elsewhere.clone(),
            };
            self.arriving.borrow_mut().insert(id.clone(), arriving);
        }
    }

    /// What automations and other servers ask of the factories.
    pub fn outside_orders(&self) -> OutsideOrders<'_> {
        OutsideOrders { leitstand: self }
    }
}

/// The orders automations and other servers have the factories make, and the issues released for them.
pub struct OutsideOrders<'a> {
    leitstand: &'a Leitstand,
}

impl OutsideOrders<'_> {
    /// Makes the orders `work` asks for in `root`, which remember `automation`; `done` hears which, or why none.
    pub fn automation_work(
        &self,
        cx: &dyn Host,
        root: &Path,
        automation: &str,
        work: &AutomationWork,
        done: Box<dyn FnOnce(Made) + Send>,
    ) {
        let done = Reply::new(
            done,
            Made::Nothing {
                why: NoOrder::Failed { message: lost() },
            },
        );
        if let Err(why) = self.may_make(root, automation) {
            return done.give(Made::Nothing { why });
        }
        match work {
            AutomationWork::Issues { most } => self.work_on_issues(root, automation, *most, done),
            AutomationWork::Order { .. } => {
                let made = match work.order(automation) {
                    Some(order) => self.make_one(cx, root, order),
                    None => Err(NoOrder::NothingReleased),
                };
                done.give(match made {
                    Ok(order) => Made::Orders { orders: vec![order] },
                    Err(why) => Made::Nothing { why },
                });
            }
        }
    }

    /// Whether `automation` may have a new order in `root` now.
    fn may_make(&self, root: &Path, automation: &str) -> Result<(), NoOrder> {
        let folders = self.leitstand.folders.borrow();
        let folder = folders.get(root).ok_or(NoOrder::NoFactory)?;
        let open = folder
            .factory
            .orders()
            .find(|o| !o.finished() && o.options().automation.as_deref() == Some(automation));
        if let Some(order) = open {
            return Err(NoOrder::StillOpen {
                order: order.id().clone(),
                title: order.title().to_string(),
            });
        }
        let arriving = self.leitstand.arriving.borrow();
        let coming = arriving
            .iter()
            .find(|(_, a)| a.root == root && a.automation.as_deref() == Some(automation));
        if let Some((id, order)) = coming {
            return Err(NoOrder::StillOpen {
                order: id.clone(),
                title: order.title.clone(),
            });
        }
        if folder.factory.regime().errors().is_empty() {
            Ok(())
        } else {
            Err(NoOrder::Refused {
                problems: vec![OptionProblem::InvalidWorkflow],
            })
        }
    }

    /// Makes `order`, which another server asks for, or gives the one that it made for the same id of that server.
    pub fn order_from(&self, cx: &dyn Host, root: &Path, order: NewOrder) -> Made {
        let nothing = |why| Made::Nothing { why };
        let Some(asked) = order.elsewhere.as_deref() else {
            return nothing(NoOrder::NothingReleased);
        };
        let known = {
            let folders = self.leitstand.folders.borrow();
            let Some(folder) = folders.get(root) else {
                return nothing(NoOrder::NoFactory);
            };
            let mut orders = folder.factory.orders();
            let made = orders.find(|o| is_same(o.options().elsewhere.as_deref(), asked));
            made.map(|order| MadeOrder {
                id: order.id().clone(),
                title: order.title().to_string(),
            })
        };
        let known = known.or_else(|| {
            let arriving = self.leitstand.arriving.borrow();
            let mut coming = arriving.iter();
            let coming = coming.find(|(_, a)| a.root == root && is_same(a.elsewhere.as_deref(), asked));
            coming.map(|(id, order)| MadeOrder {
                id: id.clone(),
                title: order.title.clone(),
            })
        });
        let made = known.map_or_else(|| self.make_one(cx, root, order), Ok);
        match made {
            Ok(order) => Made::Orders { orders: vec![order] },
            Err(why) => nothing(why),
        }
    }

    fn may_start(&self, root: &Path, order: &NewOrder) -> Result<(), NoOrder> {
        let folders = self.leitstand.folders.borrow();
        let folder = folders.get(root).ok_or(NoOrder::NoFactory)?;
        let stage = rules::stage(&folder.factory);
        let check = check_new_order(order, folder.factory.rules(), stage, false, &folder.agents);
        if check.ok() {
            Ok(())
        } else {
            Err(NoOrder::Refused {
                problems: check.problems,
            })
        }
    }

    fn make_one(&self, cx: &dyn Host, root: &Path, order: NewOrder) -> Result<MadeOrder, NoOrder> {
        self.may_start(root, &order)?;
        let title = order.title.trim().to_string();
        let id = self.leitstand.command(cx, root, crate::Command::New(order));
        id.map(|id| MadeOrder { id, title }).ok_or(NoOrder::NoFactory)
    }

    /// The folder of what is kept for `root`, while the user trusts it.
    fn trusted_project(&self, root: &Path) -> Option<PathBuf> {
        let project = self.leitstand.folders.borrow().get(root)?.project.clone();
        self.leitstand.bridge.services().is_trusted(root).then_some(project)
    }

    fn asking(&self, root: &Path) -> Option<Asking> {
        let project = self.trusted_project(root)?;
        let intake = self
            .leitstand
            .folders
            .borrow()
            .get(root)?
            .factory
            .rules()
            .intake()
            .cloned();
        let state = self
            .leitstand
            .intake
            .borrow()
            .folders
            .get(root)
            .map(|s| s.judged.clone());
        Some(Asking {
            project,
            intake,
            known: self.leitstand.known_issues(root),
            judged: state.unwrap_or_default(),
        })
    }

    /// Whether the issues of `root` may be asked for now, or why not in words.
    fn may_ask(&self, root: &Path) -> Result<(), Explained> {
        let held = self
            .leitstand
            .intake
            .borrow()
            .folders
            .get(root)
            .is_some_and(|s| s.held(ide_ci::now()));
        if held {
            return Err(Explained(failed(&ide_ci::Error::RateLimited { until: None })));
        }
        Ok(())
    }

    /// Keeps what a look at the issues of `root` learned: why labels do not count, and a rate limit.
    fn looked(&self, root: &Path, judged: Judged, error: Option<&ide_ci::Error>) {
        let mut intake = self.leitstand.intake.borrow_mut();
        let state = intake.folders.entry(root.to_path_buf()).or_default();
        state.judged.absorb(judged);
        state.hold_back(error, ide_ci::now());
    }

    fn work_on_issues(&self, root: &Path, automation: &str, most: u32, done: Reply<Made>) {
        let nothing = |why| Made::Nothing { why };
        let Some(asking) = self.asking(root) else {
            return done.give(nothing(NoOrder::NoFactory));
        };
        if let Err(Explained(message)) = self.may_ask(root) {
            return done.give(nothing(NoOrder::Failed { message }));
        }
        let services = self.leitstand.bridge.services();
        let back = self.leitstand.back();
        let (root, automation, service) = (root.to_path_buf(), automation.to_string(), services.clone());
        let folder = root.clone();
        forge::on_lane(
            &*services,
            move || {
                let client = service.client(&folder).map_err(|error| (failed(&error), Some(error)))?;
                let Asking {
                    project,
                    intake,
                    known,
                    judged,
                } = asking;
                find_released(&client, intake.as_ref(), &project, &known, judged).map_err(|why| (why.0, None))
            },
            move |found: Option<Result<Found, (String, Option<ide_ci::Error>)>>| {
                back.with(|cx| {
                    cx.leitstand()
                        .outside_orders()
                        .issues_found(&root, &automation, most, found, done)
                });
            },
        );
    }

    fn issues_found(
        &self,
        root: &Path,
        automation: &str,
        most: u32,
        found: Option<Result<Found, (String, Option<ide_ci::Error>)>>,
        done: Reply<Made>,
    ) {
        let Some(found) = found else { return };
        let nothing = |why| Made::Nothing { why };
        let found = match found {
            Ok(found) => found,
            Err((message, error)) => {
                self.looked(root, Judged::default(), error.as_ref());
                return done.give(nothing(NoOrder::Failed { message }));
            }
        };
        self.looked(root, found.judged, found.stopped.as_ref());
        if let Some(error) = found.stopped {
            return done.give(nothing(NoOrder::Failed {
                message: failed(&error),
            }));
        }
        // Another call may have made an order while the service was asked.
        if let Err(why) = self.may_make(root, automation) {
            return done.give(nothing(why));
        }
        let known = self.leitstand.known_issues(root);
        let orders: Vec<NewOrder> = found
            .released
            .into_iter()
            .filter(|(issue, _)| !known.contains(issue.url()))
            .take(usize::try_from(most).unwrap_or(usize::MAX))
            .map(|(issue, release)| NewOrder {
                flow: Flow::Single,
                automation: Some(automation.to_string()),
                ..issue_goal(released_order(&issue, release))
            })
            .collect();
        if orders.is_empty() {
            return done.give(nothing(NoOrder::NothingReleased));
        }
        // Validate the entire batch before starting any git reads. No asynchronous gap between
        // validation and reservation. A later factory refusal is visible through order_states.
        if let Some(why) = orders.iter().find_map(|order| self.may_start(root, order).err()) {
            return done.give(nothing(why));
        }
        let orders = orders
            .into_iter()
            .map(|order| MadeOrder {
                title: order.title.trim().to_owned(),
                id: self.leitstand.start_issue(root, order),
            })
            .collect();
        done.give(Made::Orders { orders });
    }

    /// Where the orders `ids` of `root` stand; deleted orders are left out. `None`
    /// while the folder has no factory.
    pub fn order_states(&self, root: &Path, ids: &[OrderId]) -> Option<Vec<OrderState>> {
        let folders = self.leitstand.folders.borrow();
        let factory = &folders.get(root)?.factory;
        let arriving = self.leitstand.arriving.borrow();
        let intake = self.leitstand.intake.borrow();
        let state = |id: &OrderId| {
            if let Some(url) = intake.folders.get(root).and_then(|state| state.refused.get(id)) {
                return Some(OrderState {
                    id: id.clone(),
                    title: url.clone(),
                    standing: crate::model::automation::OrderStanding::Failed,
                    reason: splat_i18n::t("Die Software Factory hat den Auftrag abgelehnt.").into(),
                });
            }
            let coming = || arriving.get(id).map(|a| OrderState::arriving(id, &a.title));
            factory.order(id).map(OrderState::of).or_else(coming)
        };
        Some(ids.iter().filter_map(state).collect())
    }

    /// The open issues of `root` that wait for a release, handed to `done`; none without a confirmed intake unless
    /// `all` asks for every open one.
    pub fn waiting_issues(&self, root: &Path, all: bool, done: Box<dyn FnOnce(WaitingIssues) + Send>) {
        let failed_with = |failure: String| WaitingIssues {
            failure,
            ..WaitingIssues::default()
        };
        let done = Reply::new(done, failed_with(lost()));
        let Some(asking) = self.asking(root) else {
            return done.give(failed_with(crate::model::words::no_order(&NoOrder::NoFactory)));
        };
        if !all && asking.intake.is_none() {
            return done.give(WaitingIssues::default());
        }
        if let Err(Explained(why)) = self.may_ask(root) {
            return done.give(failed_with(why));
        }
        let services = self.leitstand.bridge.services();
        let back = self.leitstand.back();
        let (root, service) = (root.to_path_buf(), services.clone());
        let folder = root.clone();
        forge::on_lane(
            &*services,
            move || {
                let client = service.client(&folder)?;
                let Asking {
                    project,
                    intake,
                    known,
                    judged,
                } = asking;
                find_waiting(&client, intake.as_ref(), &project, &known, judged)
            },
            move |found| {
                let Some(found) = found else { return };
                back.with(|cx| match found {
                    Ok((issues, judged, stopped)) => {
                        cx.leitstand().outside_orders().looked(&root, judged, stopped.as_ref());
                        done.give(WaitingIssues {
                            issues,
                            failure: String::new(),
                        });
                    }
                    Err(error) => {
                        cx.leitstand()
                            .outside_orders()
                            .looked(&root, Judged::default(), Some(&error));
                        done.give(failed_with(failed(&error)));
                    }
                });
            },
        );
    }

    /// Releases the issue at `url` of `root` for work, as the user saw it in the state `hash`; `done` hears whether it
    /// counts.
    pub fn release_issue(&self, root: &Path, url: &str, hash: &str, done: Box<dyn FnOnce(ReleaseOutcome) + Send>) {
        let refused = |why| ReleaseOutcome::Refused { why };
        let done = Reply::new(done, refused(ReleaseRefusal::Failed { message: lost() }));
        let Some(project) = self.trusted_project(root) else {
            return done.give(refused(ReleaseRefusal::NoFactory));
        };
        let services = self.leitstand.bridge.services();
        let (back, wall) = (self.leitstand.back(), self.leitstand.clock.now().wall);
        let (root, url, hash, service) = (root.to_path_buf(), url.to_string(), hash.to_string(), services.clone());
        let (folder, page) = (root.clone(), url.clone());
        forge::on_lane(
            &*services,
            move || check_click(service.client(&folder), &page, &hash, wall),
            move |checked| {
                let (number, release) = match checked {
                    Some(Ok(checked)) => checked,
                    Some(Err(why)) => return done.give(refused(why)),
                    None => return,
                };
                // The answer is dropped with the job where the lane takes no more, which says so.
                let _ = ide_core::lane::DISK.try_run(move || {
                    let kept = releases::keep(&project, &url, number, release.clone(), wall);
                    done.give(match kept {
                        Ok(()) => ReleaseOutcome::Released { release },
                        Err(error) => refused(ReleaseRefusal::Failed {
                            message: error.explain(),
                        }),
                    });
                    ide_core::main_thread::main_soon(move || {
                        back.with(|cx| cx.leitstand().poll_soon(&root));
                    });
                });
            },
        );
    }

    /// The recurring orders of the workflow file of `root`, confirmed or not.
    pub fn recurring_lines(&self, root: &Path) -> Vec<RecurringLine> {
        let folders = self.leitstand.folders.borrow();
        let Some(folder) = folders.get(root) else {
            return Vec::new();
        };
        let rules = folder.factory.rules();
        let waiting = rules.pending().iter().find_map(|loosening| match loosening {
            Loosening::RecurringOrders { orders } => Some(orders.as_slice()),
            _ => None,
        });
        let line = |on| {
            move |order: &ide_factory::workflow::recurring::RecurringOrder| RecurringLine {
                title: order.title().to_string(),
                interval: order.interval(),
                on,
            }
        };
        let on = rules.recurring().iter().map(line(true));
        on.chain(waiting.unwrap_or_default().iter().map(line(false))).collect()
    }
}

/// `order` with its title as its goal where the issue has no text, which an order cannot start without.
fn issue_goal(mut order: NewOrder) -> NewOrder {
    if order.goal.trim().is_empty() {
        order.goal.clone_from(&order.title);
    }
    order
}
