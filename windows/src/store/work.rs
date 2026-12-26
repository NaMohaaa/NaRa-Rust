//! Waiting for the other process. When it ends in the middle of its work, nobody says so and the work never completes. So it is asked
//! again and again how it is, which fails once the process is gone.

use super::bindings::{InstallProgress, InstallResult};
use nara_core::Cancellation;
use nara_core::log;
use nara_core::store::StoreProgress;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RPC_E_TIMEOUT;
use windows::core::{Error, Ref, Result, RuntimeType};
use windows_future::{
    AsyncOperationProgressHandler, AsyncStatus, IAsyncOperation, IAsyncOperationWithProgress,
};

const SHORTEST_PAUSE: Duration = Duration::from_millis(5);
const LONGEST_PAUSE: Duration = Duration::from_millis(100);

/// Something that WinGet does meanwhile.
pub trait Work {
    type Result;

    fn state(&self) -> Result<AsyncStatus>;
    fn result(&self) -> Result<Self::Result>;
    fn stop(&self) -> Result<()>;

    fn wait_and(
        &self,
        limit: Option<Duration>,
        mut meanwhile: impl FnMut(),
    ) -> Result<Self::Result> {
        let start = Instant::now();
        let mut pause = SHORTEST_PAUSE;
        while self.state()? == AsyncStatus::Started {
            meanwhile();
            if limit.is_some_and(|limit| start.elapsed() > limit) {
                let _ = self.stop();
                return Err(Error::new(RPC_E_TIMEOUT, "no answer"));
            }
            thread::sleep(pause);
            pause = (pause * 2).min(LONGEST_PAUSE);
        }
        meanwhile();
        self.result()
    }

    fn wait(&self, limit: Option<Duration>) -> Result<Self::Result> {
        self.wait_and(limit, || {})
    }
}

impl<T: RuntimeType + 'static> Work for IAsyncOperation<T> {
    type Result = T;

    fn state(&self) -> Result<AsyncStatus> {
        self.Status()
    }

    fn result(&self) -> Result<T> {
        self.GetResults()
    }

    fn stop(&self) -> Result<()> {
        self.Cancel()
    }
}

impl<T: RuntimeType + 'static, P: RuntimeType + 'static> Work
    for IAsyncOperationWithProgress<T, P>
{
    type Result = T;

    fn state(&self) -> Result<AsyncStatus> {
        self.Status()
    }

    fn result(&self) -> Result<T> {
        self.GetResults()
    }

    fn stop(&self) -> Result<()> {
        self.Cancel()
    }
}

/// Passes on how far it is, and stops it when somebody wants that and it is not too late. `tell` returns once the step was heard of:
/// whoever wanted to cancel before that was told yes, so it still counts.
pub fn watch(
    work: &IAsyncOperationWithProgress<InstallResult, InstallProgress>,
    translate: fn(InstallProgress) -> StoreProgress,
    tell: &dyn Fn(StoreProgress),
    cancellation: &Cancellation,
) -> Result<InstallResult> {
    let (sender, steps) = mpsc::channel();
    let hear = move |_: Ref<'_, _>, step: Ref<'_, InstallProgress>| {
        // Nobody listens any more once it is done.
        let _ = sender.send(translate(*step));
        Ok(())
    };
    work.SetProgress(&AsyncOperationProgressHandler::new(hear))?;
    let (mut last, mut was_stopped) = (StoreProgress::default(), false);
    work.wait_and(None, || {
        let before = last;
        // Only the newest matters.
        if let Some(step) = steps.try_iter().last()
            && step != last
        {
            last = step;
            tell(step);
        }
        if cancellation.is_cancelled() && before.can_be_cancelled() && !was_stopped {
            was_stopped = true;
            if let Err(error) = work.stop() {
                log::warn(format_args!("Cancelling: {error}"));
            }
        }
    })
}
