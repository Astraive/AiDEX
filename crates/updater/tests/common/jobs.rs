//! Running install jobs to an end, or step by step.

use std::{
    path::Path,
    sync::{Mutex, mpsc},
    time::Duration,
};

use aidex_updater::{
    Checkpoint, UpdateSource,
    jobs::{InstallJob, InstallJobs, JobState},
};

use super::{Fixture, config};

/// Long enough for a loaded machine; every wait ends as soon as the job does.
pub const PATIENCE: Duration = Duration::from_secs(120);

pub fn jobs(fixture: &Fixture) -> InstallJobs {
    InstallJobs::new(config(fixture.trust()))
}

/// Run a job to its end.
pub fn run(jobs: &InstallJobs, source: &UpdateSource, root: &Path) -> InstallJob {
    let started = jobs.start(source.clone(), root).unwrap();
    assert_eq!(started.state, JobState::Running);
    let ended = jobs.wait(&started.id, PATIENCE).unwrap();
    assert_ne!(ended.state, JobState::Running, "{ended:?}");
    ended
}

/// Jobs that stop at every checkpoint until they are told to go on.
pub struct Stepped {
    pub jobs: InstallJobs,
    reached: mpsc::Receiver<Checkpoint>,
    go: mpsc::Sender<()>,
}

impl Stepped {
    pub fn new(fixture: &Fixture) -> Self {
        let (tell, reached) = mpsc::channel();
        let (go, wait) = mpsc::channel();
        let wait = Mutex::new((tell, wait));
        let jobs = jobs(fixture).with_faults(move |checkpoint| {
            let (tell, wait) = &*wait.lock().unwrap();
            // Nobody listens any more once the test has seen enough.
            let _ = tell.send(checkpoint);
            let _ = wait.recv();
            Ok(())
        });
        Self { jobs, reached, go }
    }

    /// Let the job run until it is at `checkpoint`.
    pub fn until(&self, checkpoint: Checkpoint) {
        while self.reached.recv_timeout(PATIENCE).unwrap() != checkpoint {
            self.go.send(()).unwrap();
        }
    }

    /// Let the job run to its end.
    pub fn finish(self, id: &str) -> InstallJob {
        drop((self.reached, self.go));
        self.jobs.wait(id, PATIENCE).unwrap()
    }
}
