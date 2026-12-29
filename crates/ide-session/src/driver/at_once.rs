//! Whether what a view sends would go to the agent as it is sent; a guess for who prepares it, as only the call itself
//! finds out.

use ide_thread::Status;

use super::{Driver, Prompt, compacting};

/// Whether a prompt would begin a turn of its own now.
pub(crate) fn sends(driver: &Driver) -> bool {
    #[cfg(feature = "checkpoints")]
    let takes_checkpoint = driver.checkpoints.are_taken();
    #[cfg(not(feature = "checkpoints"))]
    let takes_checkpoint = false;
    driver.running.is_idle()
        && driver.outgoing.is_empty()
        && driver.is_ready()
        && !driver.is_ended()
        && !driver.restart.holds()
        && !takes_checkpoint
        && !compacting(driver.thread())
}

/// Whether `prompt` goes into the turn that runs: not past prompts that wait already, nor into one the user stopped,
/// which an agent that does not react would take with it as it is ended, nor while a request waits
/// for its answer or the agent compacts outside a turn.
pub(crate) fn joins(driver: &Driver, prompt: &Prompt) -> bool {
    let thread = driver.agent.snapshot();
    driver.agent.joining().is_some()
        && driver.for_user()
        && driver.is_ready()
        && !driver.unheeded()
        && prompt.schema.is_none()
        && driver.outgoing.is_empty()
        && !driver.running.waits()
        && thread.status() == Status::Running
        && (!driver.running.is_idle() || !compacting(&thread))
}

/// Whether a message would go into the turn that runs now.
pub(crate) fn steers(driver: &Driver) -> bool {
    !driver.is_ended() && driver.for_user() && !queues_messages(driver)
}

/// Whether a message into the turn that runs has to wait as a prompt instead.
pub(super) fn queues_messages(driver: &Driver) -> bool {
    !driver.agent.is_replay() && (driver.restart.holds() || driver.unheeded() || !driver.agent.is_ready())
}
