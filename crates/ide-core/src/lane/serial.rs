//! A thread of its own for work that must keep its order, such as the calls to one session of a server: a job may ask
//! to be made again after a pause, before the jobs after it, and the jobs that come meanwhile wait their turn.

use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SendError, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

/// What a job on a serial lane does next.
pub enum Step {
    Done,
    /// It is to be made again after the pause, before the jobs after it.
    Again(Duration, SerialJob),
}

pub type SerialJob = Box<dyn FnOnce() -> Step + Send>;

/// Why a serial lane took no job.
pub enum Unqueued {
    /// As many jobs as the lane takes wait already, counting those held back by a pause.
    Full,
    /// The lane's thread ended, so the job comes back.
    Ended(SerialJob),
}

impl std::fmt::Debug for Unqueued {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unqueued::Full => f.write_str("Full"),
            Unqueued::Ended(_) => f.write_str("Ended"),
        }
    }
}

/// A thread that runs its jobs one after the other and ends once the lane is dropped, dropping a job that waits for
/// its pause then.
pub struct Serial {
    jobs: Sender<SerialJob>,
    waiting: Arc<AtomicUsize>,
    depth: usize,
    thread: Arc<OnceLock<ThreadId>>,
}

impl Serial {
    /// Starts a lane called `name` that holds up to `depth` jobs waiting.
    pub fn start(name: &str, depth: usize) -> io::Result<Serial> {
        let (jobs, queue) = channel();
        let waiting = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&waiting);
        let thread = Arc::new(OnceLock::new());
        let mine = Arc::clone(&thread);
        crate::thread::detach(name, move || {
            let _ = mine.set(std::thread::current().id());
            drive(&queue, &counted);
        })
        .map_err(|unstarted| unstarted.error)?;
        Ok(Serial {
            jobs,
            waiting,
            depth,
            thread,
        })
    }

    /// Whether the calling thread is the lane's own, as in one of its jobs.
    pub fn runs_here(&self) -> bool {
        self.thread.get() == Some(&std::thread::current().id())
    }

    /// Queues `job` after the jobs before it.
    pub fn run(&self, job: SerialJob) -> Result<(), Unqueued> {
        if self.waiting.fetch_add(1, Ordering::SeqCst) >= self.depth {
            self.waiting.fetch_sub(1, Ordering::SeqCst);
            return Err(Unqueued::Full);
        }
        self.jobs.send(job).map_err(|SendError(job)| {
            self.waiting.fetch_sub(1, Ordering::SeqCst);
            Unqueued::Ended(job)
        })
    }
}

/// Runs `job` on a thread called `name` that ends with it, waiting out every pause it asks for.
pub fn alone(name: &str, job: SerialJob) -> io::Result<()> {
    let (held, queue) = channel::<SerialJob>();
    crate::thread::detach(name, move || {
        run_through(job, &queue, &mut VecDeque::new());
        drop(held);
    })
    .map_err(|unstarted| unstarted.error)
}

fn drive(queue: &Receiver<SerialJob>, waiting: &AtomicUsize) {
    let mut later = VecDeque::new();
    loop {
        let job = match later.pop_front() {
            Some(job) => job,
            None => match queue.recv() {
                Ok(job) => job,
                Err(_) => return,
            },
        };
        waiting.fetch_sub(1, Ordering::SeqCst);
        if !run_through(job, queue, &mut later) {
            return;
        }
    }
}

/// Runs `job` until it is done, the jobs that come during a pause waiting in `later`; false where the lane was let go
/// during a pause.
fn run_through(job: SerialJob, queue: &Receiver<SerialJob>, later: &mut VecDeque<SerialJob>) -> bool {
    let mut job = job;
    loop {
        let Step::Again(pause, again) = job() else {
            return true;
        };
        let until = Instant::now() + pause;
        loop {
            match queue.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(next) => later.push_back(next),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return false,
            }
        }
        job = again;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    const WAIT: Duration = Duration::from_secs(5);

    #[test]
    fn a_lane_knows_its_own_thread() {
        let lane = std::sync::Arc::new(Serial::start("serial-here", 2).unwrap());
        assert!(!lane.runs_here());
        let (tell, heard) = channel();
        let inside = std::sync::Arc::clone(&lane);
        lane.run(Box::new(move || {
            tell.send(inside.runs_here()).unwrap_or_default();
            Step::Done
        }))
        .unwrap();
        assert_eq!(heard.recv_timeout(WAIT).ok(), Some(true));
    }

    #[test]
    fn jobs_held_back_by_a_pause_count_against_the_depth() {
        let lane = Serial::start("serial-test", 2).unwrap();
        let (started, running) = channel();
        let (release, held) = channel::<()>();
        lane.run(Box::new(move || {
            started.send(()).unwrap_or_default();
            let _ = held.recv_timeout(WAIT);
            Step::Again(Duration::from_millis(1), Box::new(|| Step::Done))
        }))
        .unwrap();
        running.recv_timeout(WAIT).unwrap();
        let (tell, heard) = channel();
        for n in 0..2 {
            let tell = tell.clone();
            lane.run(Box::new(move || {
                tell.send(n).unwrap_or_default();
                Step::Done
            }))
            .unwrap();
        }
        assert!(matches!(lane.run(Box::new(|| Step::Done)), Err(Unqueued::Full)));
        release.send(()).unwrap();
        let order: Vec<i32> = (0..2).map(|_| heard.recv_timeout(WAIT).unwrap()).collect();
        assert_eq!(order, vec![0, 1]);
    }

    #[test]
    fn a_job_made_again_comes_before_the_jobs_after_it() {
        let lane = Serial::start("serial-test", 8).unwrap();
        let (tell, heard) = channel();
        let (first, again) = (tell.clone(), tell.clone());
        lane.run(Box::new(move || {
            first.send("first").unwrap_or_default();
            Step::Again(
                Duration::from_millis(20),
                Box::new(move || {
                    again.send("again").unwrap_or_default();
                    Step::Done
                }),
            )
        }))
        .unwrap();
        lane.run(Box::new(move || {
            tell.send("next").unwrap_or_default();
            Step::Done
        }))
        .unwrap();
        let order: Vec<&str> = (0..3).map(|_| heard.recv_timeout(WAIT).unwrap()).collect();
        assert_eq!(order, vec!["first", "again", "next"]);
    }
}
