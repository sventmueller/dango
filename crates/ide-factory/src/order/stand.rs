//! Where an order stands: its station with the phases that station has (E519). The log keeps station and phase as two
//! entries, [`Phase`] being the flat form of both; a phase that is not one of the station's leaves the order idle
//! there, so it decides its next step anew.

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

use crate::event::Phase;
use crate::ids::{OperationId, PromptId};
use crate::station::{Role, Station};

/// What the order does at its station: what any station can wait for, or a phase of its own.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum At<P> {
    /// Nothing; the next step is decided from the station.
    Idle,
    /// Checkpoints or the worktree go, after an abort, a split or the take-over.
    Cleaning(OperationId),
    /// A restart checks whether an operation happened.
    Verifying(OperationId),
    On(P),
}

/// Getting the worktree and its frozen configuration ready.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Setup {
    Preparing(OperationId),
    Freezing,
}

/// A role's session and its turns.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Talk {
    Starting { role: Role, index: usize },
    Turn(PromptId),
    Retrying,
}

/// Saving changes of the worktree: a turn's, or the reversal of rejected hunks.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Save {
    TurnScan,
    Committing(OperationId),
    Refs,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Intake {
    Slot,
    Predecessors,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Spec {
    /// Held before the build until it may build.
    Slot,
    Parts,
    Setup(Setup),
    Talk(Talk),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Build {
    Setup(Setup),
    Talk(Talk),
    Save(Save),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Review {
    /// The target goes in again after the builder resolved its conflicts, before the diff is read.
    Merging(OperationId),
    Diffing,
    Scanning,
    Gate(usize),
    Input,
    Manifest,
    Talk(Talk),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Acceptance {
    Rejecting,
    Save(Save),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum TakeOver {
    Queue,
    Merging(OperationId),
    Comparing,
    Manifest,
    TakingOver(OperationId),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Done {
    PublishScan,
    Publishing(OperationId),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Stand {
    Intake(At<Intake>),
    Spec(At<Spec>),
    Build(At<Build>),
    Review(At<Review>),
    Acceptance(At<Acceptance>),
    TakeOver(At<TakeOver>),
    Done(At<Done>),
}

/// A phase that is none of the asked group, handed back.
type Other = Phase;

impl Stand {
    pub(super) fn new(station: Station, phase: Phase) -> Stand {
        match station {
            Station::Intake => Stand::Intake(At::of(phase)),
            Station::Spec => Stand::Spec(At::of(phase)),
            Station::Build => Stand::Build(At::of(phase)),
            Station::Review => Stand::Review(At::of(phase)),
            Station::Acceptance => Stand::Acceptance(At::of(phase)),
            Station::TakeOver => Stand::TakeOver(At::of(phase)),
            Station::Done => Stand::Done(At::of(phase)),
        }
    }

    pub(super) fn station(&self) -> Station {
        match self {
            Stand::Intake(_) => Station::Intake,
            Stand::Spec(_) => Station::Spec,
            Stand::Build(_) => Station::Build,
            Stand::Review(_) => Station::Review,
            Stand::Acceptance(_) => Station::Acceptance,
            Stand::TakeOver(_) => Station::TakeOver,
            Stand::Done(_) => Station::Done,
        }
    }

    pub(super) fn phase(&self) -> Phase {
        match self {
            Stand::Intake(at) => at.phase(),
            Stand::Spec(at) => at.phase(),
            Stand::Build(at) => at.phase(),
            Stand::Review(at) => at.phase(),
            Stand::Acceptance(at) => at.phase(),
            Stand::TakeOver(at) => at.phase(),
            Stand::Done(at) => at.phase(),
        }
    }
}

/// The log's names, which the order serialises beside its other fields.
impl Serialize for Stand {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut fields = serializer.serialize_struct("Stand", 2)?;
        fields.serialize_field("station", &self.station())?;
        fields.serialize_field("phase", &self.phase())?;
        fields.end()
    }
}

impl<P: TryFrom<Phase> + Clone + Into<Phase>> At<P> {
    fn of(phase: Phase) -> At<P> {
        match phase {
            Phase::Idle => At::Idle,
            Phase::Cleaning { op } => At::Cleaning(op),
            Phase::Verifying { op } => At::Verifying(op),
            other => P::try_from(other).map_or(At::Idle, At::On),
        }
    }

    fn phase(&self) -> Phase {
        match self {
            At::Idle => Phase::Idle,
            At::Cleaning(op) => Phase::Cleaning { op: op.clone() },
            At::Verifying(op) => Phase::Verifying { op: op.clone() },
            At::On(phase) => phase.clone().into(),
        }
    }
}

impl TryFrom<Phase> for Setup {
    type Error = Other;

    fn try_from(phase: Phase) -> Result<Setup, Other> {
        match phase {
            Phase::Preparing { op } => Ok(Setup::Preparing(op)),
            Phase::Freezing => Ok(Setup::Freezing),
            other => Err(other),
        }
    }
}

impl From<Setup> for Phase {
    fn from(setup: Setup) -> Phase {
        match setup {
            Setup::Preparing(op) => Phase::Preparing { op },
            Setup::Freezing => Phase::Freezing,
        }
    }
}

impl TryFrom<Phase> for Talk {
    type Error = Other;

    fn try_from(phase: Phase) -> Result<Talk, Other> {
        match phase {
            Phase::Starting { role, index } => Ok(Talk::Starting { role, index }),
            Phase::Turn { prompt } => Ok(Talk::Turn(prompt)),
            Phase::Retrying => Ok(Talk::Retrying),
            other => Err(other),
        }
    }
}

impl From<Talk> for Phase {
    fn from(talk: Talk) -> Phase {
        match talk {
            Talk::Starting { role, index } => Phase::Starting { role, index },
            Talk::Turn(prompt) => Phase::Turn { prompt },
            Talk::Retrying => Phase::Retrying,
        }
    }
}

impl TryFrom<Phase> for Save {
    type Error = Other;

    fn try_from(phase: Phase) -> Result<Save, Other> {
        match phase {
            Phase::TurnScan => Ok(Save::TurnScan),
            Phase::Committing { op } => Ok(Save::Committing(op)),
            Phase::Refs => Ok(Save::Refs),
            other => Err(other),
        }
    }
}

impl From<Save> for Phase {
    fn from(save: Save) -> Phase {
        match save {
            Save::TurnScan => Phase::TurnScan,
            Save::Committing(op) => Phase::Committing { op },
            Save::Refs => Phase::Refs,
        }
    }
}

impl TryFrom<Phase> for Intake {
    type Error = Other;

    fn try_from(phase: Phase) -> Result<Intake, Other> {
        match phase {
            Phase::Slot => Ok(Intake::Slot),
            Phase::Predecessors => Ok(Intake::Predecessors),
            other => Err(other),
        }
    }
}

impl From<Intake> for Phase {
    fn from(intake: Intake) -> Phase {
        match intake {
            Intake::Slot => Phase::Slot,
            Intake::Predecessors => Phase::Predecessors,
        }
    }
}

impl TryFrom<Phase> for Spec {
    type Error = Other;

    fn try_from(phase: Phase) -> Result<Spec, Other> {
        match phase {
            Phase::Slot => Ok(Spec::Slot),
            Phase::Parts => Ok(Spec::Parts),
            other => Setup::try_from(other)
                .map(Spec::Setup)
                .or_else(|other| Talk::try_from(other).map(Spec::Talk)),
        }
    }
}

impl From<Spec> for Phase {
    fn from(spec: Spec) -> Phase {
        match spec {
            Spec::Slot => Phase::Slot,
            Spec::Parts => Phase::Parts,
            Spec::Setup(setup) => setup.into(),
            Spec::Talk(talk) => talk.into(),
        }
    }
}

impl TryFrom<Phase> for Build {
    type Error = Other;

    fn try_from(phase: Phase) -> Result<Build, Other> {
        Setup::try_from(phase)
            .map(Build::Setup)
            .or_else(|other| Talk::try_from(other).map(Build::Talk))
            .or_else(|other| Save::try_from(other).map(Build::Save))
    }
}

impl From<Build> for Phase {
    fn from(build: Build) -> Phase {
        match build {
            Build::Setup(setup) => setup.into(),
            Build::Talk(talk) => talk.into(),
            Build::Save(save) => save.into(),
        }
    }
}

impl TryFrom<Phase> for Review {
    type Error = Other;

    fn try_from(phase: Phase) -> Result<Review, Other> {
        match phase {
            Phase::Merging { op } => Ok(Review::Merging(op)),
            Phase::Diffing => Ok(Review::Diffing),
            Phase::Scanning => Ok(Review::Scanning),
            Phase::Gate { index } => Ok(Review::Gate(index)),
            Phase::ReviewInput => Ok(Review::Input),
            Phase::Manifest => Ok(Review::Manifest),
            other => Talk::try_from(other).map(Review::Talk),
        }
    }
}

impl From<Review> for Phase {
    fn from(review: Review) -> Phase {
        match review {
            Review::Merging(op) => Phase::Merging { op },
            Review::Diffing => Phase::Diffing,
            Review::Scanning => Phase::Scanning,
            Review::Gate(index) => Phase::Gate { index },
            Review::Input => Phase::ReviewInput,
            Review::Manifest => Phase::Manifest,
            Review::Talk(talk) => talk.into(),
        }
    }
}

impl TryFrom<Phase> for Acceptance {
    type Error = Other;

    fn try_from(phase: Phase) -> Result<Acceptance, Other> {
        match phase {
            Phase::Rejecting => Ok(Acceptance::Rejecting),
            other => Save::try_from(other).map(Acceptance::Save),
        }
    }
}

impl From<Acceptance> for Phase {
    fn from(acceptance: Acceptance) -> Phase {
        match acceptance {
            Acceptance::Rejecting => Phase::Rejecting,
            Acceptance::Save(save) => save.into(),
        }
    }
}

impl TryFrom<Phase> for TakeOver {
    type Error = Other;

    fn try_from(phase: Phase) -> Result<TakeOver, Other> {
        match phase {
            Phase::Queue => Ok(TakeOver::Queue),
            Phase::Merging { op } => Ok(TakeOver::Merging(op)),
            Phase::Comparing => Ok(TakeOver::Comparing),
            Phase::Manifest => Ok(TakeOver::Manifest),
            Phase::TakingOver { op } => Ok(TakeOver::TakingOver(op)),
            other => Err(other),
        }
    }
}

impl From<TakeOver> for Phase {
    fn from(take_over: TakeOver) -> Phase {
        match take_over {
            TakeOver::Queue => Phase::Queue,
            TakeOver::Merging(op) => Phase::Merging { op },
            TakeOver::Comparing => Phase::Comparing,
            TakeOver::Manifest => Phase::Manifest,
            TakeOver::TakingOver(op) => Phase::TakingOver { op },
        }
    }
}

impl TryFrom<Phase> for Done {
    type Error = Other;

    fn try_from(phase: Phase) -> Result<Done, Other> {
        match phase {
            Phase::PublishScan => Ok(Done::PublishScan),
            Phase::Publishing { op } => Ok(Done::Publishing(op)),
            other => Err(other),
        }
    }
}

impl From<Done> for Phase {
    fn from(done: Done) -> Phase {
        match done {
            Done::PublishScan => Phase::PublishScan,
            Done::Publishing(op) => Phase::Publishing { op },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op() -> OperationId {
        OperationId("o-1-3".into())
    }

    /// Every phase with the stations it belongs to.
    fn belongs() -> Vec<(Phase, Vec<Station>)> {
        use Station::{Acceptance, Build, Done, Intake, Review, Spec, TakeOver};
        let (all, talks) = (Station::ALL.to_vec(), vec![Spec, Build, Review]);
        let prompt = PromptId(4);
        let role = Role::Builder;
        vec![
            (Phase::Idle, all.clone()),
            (Phase::Cleaning { op: op() }, all.clone()),
            (Phase::Verifying { op: op() }, all),
            (Phase::Slot, vec![Intake, Spec]),
            (Phase::Predecessors, vec![Intake]),
            (Phase::Parts, vec![Spec]),
            (Phase::Preparing { op: op() }, vec![Spec, Build]),
            (Phase::Freezing, vec![Spec, Build]),
            (Phase::Starting { role, index: 1 }, talks.clone()),
            (Phase::Turn { prompt }, talks.clone()),
            (Phase::Retrying, talks),
            (Phase::TurnScan, vec![Build, Acceptance]),
            (Phase::Committing { op: op() }, vec![Build, Acceptance]),
            (Phase::Refs, vec![Build, Acceptance]),
            (Phase::Diffing, vec![Review]),
            (Phase::Scanning, vec![Review]),
            (Phase::Gate { index: 2 }, vec![Review]),
            (Phase::ReviewInput, vec![Review]),
            (Phase::Rejecting, vec![Acceptance]),
            (Phase::Manifest, vec![Review, TakeOver]),
            (Phase::Queue, vec![TakeOver]),
            (Phase::Merging { op: op() }, vec![Review, TakeOver]),
            (Phase::Comparing, vec![TakeOver]),
            (Phase::TakingOver { op: op() }, vec![TakeOver]),
            (Phase::PublishScan, vec![Done]),
            (Phase::Publishing { op: op() }, vec![Done]),
        ]
    }

    #[test]
    fn a_station_keeps_its_own_phases_and_is_idle_in_any_other() {
        for (phase, stations) in belongs() {
            for station in Station::ALL {
                let stand = Stand::new(station, phase.clone());
                let kept = if stations.contains(&station) {
                    phase.clone()
                } else {
                    Phase::Idle
                };
                assert_eq!((stand.station(), stand.phase()), (station, kept), "{phase:?}");
            }
        }
    }
}
