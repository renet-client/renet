//! `engine/shared/jobs.{h,cpp}`: `IJob` and `CJobPool`.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

/// `IJob::EJobState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobState {
    /// Queued in the pool, not started yet.
    Queued = 0,
    Running = 1,
    /// Finished successfully.
    Done = 2,
    /// Aborted before it was started or while it was running.
    Aborted = 3,
}

impl JobState {
    fn from_u8(v: u8) -> JobState {
        match v {
            0 => JobState::Queued,
            1 => JobState::Running,
            2 => JobState::Done,
            _ => JobState::Aborted,
        }
    }
}

/// The state every job carries (`IJob::m_State`, `m_Abortable`).
#[derive(Debug)]
pub struct JobCore {
    state: AtomicU8,
    abortable: AtomicBool,
}

impl Default for JobCore {
    fn default() -> Self {
        JobCore {
            state: AtomicU8::new(JobState::Queued as u8),
            abortable: AtomicBool::new(false),
        }
    }
}

impl JobCore {
    pub fn new() -> Self {
        Self::default()
    }

    /// `IJob::State`.
    pub fn state(&self) -> JobState {
        JobState::from_u8(self.state.load(Ordering::SeqCst))
    }

    /// `IJob::Done`: finished or aborted.
    pub fn done(&self) -> bool {
        !matches!(self.state(), JobState::Queued | JobState::Running)
    }

    /// `IJob::Abortable`.
    pub fn set_abortable(&self, abortable: bool) {
        self.abortable.store(abortable, Ordering::SeqCst);
    }

    /// `IJob::IsAbortable`.
    pub fn is_abortable(&self) -> bool {
        self.abortable.load(Ordering::SeqCst)
    }

    /// `IJob::Abort` (the base implementation): marks the job aborted if it
    /// is abortable.
    pub fn abort(&self) -> bool {
        if !self.is_abortable() {
            return false;
        }
        self.state.store(JobState::Aborted as u8, Ordering::SeqCst);
        true
    }

    fn compare_exchange(&self, current: JobState, new: JobState) -> Result<JobState, JobState> {
        self.state
            .compare_exchange(current as u8, new as u8, Ordering::SeqCst, Ordering::SeqCst)
            .map(JobState::from_u8)
            .map_err(JobState::from_u8)
    }
}

/// `IJob`: work for the [`JobPool`]. Implementors embed a [`JobCore`].
pub trait Job: Send + Sync {
    fn core(&self) -> &JobCore;
    /// `Run`, called once on a worker thread.
    fn run(&self);
    /// `Abort`; overriding implementations call `self.core().abort()` first,
    /// like `IJob::Abort()`.
    fn abort(&self) -> bool {
        self.core().abort()
    }

    fn state(&self) -> JobState {
        self.core().state()
    }

    fn done(&self) -> bool {
        self.core().done()
    }
}

/// A job made from a closure (the lambda jobs of the client).
pub struct FnJob<F: Fn() + Send + Sync> {
    core: JobCore,
    f: F,
}

impl<F: Fn() + Send + Sync> FnJob<F> {
    pub fn new(f: F) -> Arc<Self> {
        Arc::new(FnJob {
            core: JobCore::new(),
            f,
        })
    }
}

impl<F: Fn() + Send + Sync> Job for FnJob<F> {
    fn core(&self) -> &JobCore {
        &self.core
    }
    fn run(&self) {
        (self.f)()
    }
}

struct Queue {
    jobs: VecDeque<Arc<dyn Job>>,
    /// `sphore` count.
    signals: usize,
}

struct Shared {
    shutdown: AtomicBool,
    queue: Mutex<Queue>,
    cond: Condvar,
    running: Mutex<Vec<Arc<dyn Job>>>,
}

/// `CJobPool`: a FIFO queue served by worker threads.
pub struct JobPool {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Default for JobPool {
    fn default() -> Self {
        JobPool {
            shared: Arc::new(Shared {
                shutdown: AtomicBool::new(true),
                queue: Mutex::new(Queue {
                    jobs: VecDeque::new(),
                    signals: 0,
                }),
                cond: Condvar::new(),
                running: Mutex::new(Vec::new()),
            }),
            threads: Vec::new(),
        }
    }
}

fn run_loop(shared: &Shared) {
    loop {
        let job = {
            let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            while q.signals == 0 {
                q = shared.cond.wait(q).unwrap_or_else(|e| e.into_inner());
            }
            q.signals -= 1;
            q.jobs.pop_front()
        };
        if let Some(job) = job {
            match job
                .core()
                .compare_exchange(JobState::Queued, JobState::Running)
            {
                Ok(_) => {}
                Err(JobState::Aborted) => continue,
                Err(_) => panic!("Job state invalid. Job was reused or uninitialized."),
            }
            shared
                .running
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(job.clone());
            job.run();
            {
                let mut running = shared.running.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(i) = running.iter().position(|j| Arc::ptr_eq(j, &job)) {
                    running.remove(i);
                }
            }
            match job
                .core()
                .compare_exchange(JobState::Running, JobState::Done)
            {
                Ok(_) | Err(JobState::Aborted) => {}
                Err(_) => panic!("Job state invalid, must be either running or aborted"),
            }
        } else if shared.shutdown.load(Ordering::SeqCst) {
            break;
        }
    }
}

impl JobPool {
    pub fn new() -> Self {
        Self::default()
    }

    /// `Init`: starts `num_threads` workers named `CJobPool W<i>`.
    pub fn init(&mut self, num_threads: usize) {
        assert!(
            self.shared.shutdown.load(Ordering::SeqCst),
            "Job pool already running"
        );
        self.shared.shutdown.store(false, Ordering::SeqCst);
        {
            let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.jobs.clear();
            q.signals = 0;
        }
        for i in 0..num_threads {
            let shared = self.shared.clone();
            let handle = std::thread::Builder::new()
                .name(format!("CJobPool W{i}"))
                .spawn(move || run_loop(&shared))
                .expect("failed to start job pool thread");
            self.threads.push(handle);
        }
    }

    /// `Shutdown`: aborts the abortable queued and running jobs, runs the
    /// rest and joins the workers.
    pub fn shutdown(&mut self) {
        assert!(
            !self.shared.shutdown.load(Ordering::SeqCst),
            "Job pool already shut down"
        );
        self.shared.shutdown.store(true, Ordering::SeqCst);
        {
            let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.jobs.retain(|job| !job.abort());
        }
        for job in self
            .shared
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
        {
            job.abort();
        }
        {
            let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.signals += self.threads.len();
        }
        self.shared.cond.notify_all();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }

    /// `Add`: queues the job; after shutdown it is aborted instead.
    pub fn add(&self, job: Arc<dyn Job>) {
        if self.shared.shutdown.load(Ordering::SeqCst) {
            job.abort();
            return;
        }
        {
            let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.jobs.push_back(job);
            q.signals += 1;
        }
        self.shared.cond.notify_one();
    }
}

impl Drop for JobPool {
    fn drop(&mut self) {
        if !self.shared.shutdown.load(Ordering::SeqCst) {
            self.shutdown();
        }
    }
}
