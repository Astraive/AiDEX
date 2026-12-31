use std::{sync::Mutex, thread, time::Instant};

use portable_pty::Child;
use win32job::{ExtendedLimitInfo, Job};

use super::{GRACE, INTERVAL};
use crate::{End, lock::locked};

/// A job object with the shell in it. What a member starts is a member too and cannot
/// leave, and closing the job, also by the end of AiDEX, ends them all.
pub(crate) struct Tree {
    job: Mutex<Option<Job>>,
}

impl Tree {
    /// Put the shell in a job, right after it was started and before it is ready to start
    /// anything itself.
    pub(crate) fn contain(child: &dyn Child, _mark: &str) -> Result<Self, String> {
        let shell = child.as_raw_handle().ok_or("the shell has no handle")?;
        let mut info = ExtendedLimitInfo::new();
        info.limit_kill_on_job_close();
        let job = Job::create_with_limit_info(&info).map_err(|error| error.to_string())?;
        job.assign_process(shell as isize)
            .map_err(|error| error.to_string())?;
        Ok(Self {
            job: Mutex::new(Some(job)),
        })
    }

    pub(crate) fn shell_ended(&self) {}

    pub(crate) fn has_ended(&self) -> bool {
        locked(&self.job).is_none()
    }

    pub(crate) fn end(&self, how: End) -> Result<(), String> {
        let mut job = locked(&self.job);
        if let (End::Hangup, Some(job)) = (how, job.as_ref()) {
            let deadline = Instant::now() + GRACE;
            let is_empty = || job.query_process_id_list().is_ok_and(|all| all.is_empty());
            while !is_empty() && Instant::now() < deadline {
                thread::sleep(INTERVAL);
            }
        }
        drop(job.take());
        Ok(())
    }
}
