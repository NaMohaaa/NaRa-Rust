use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, RwLock};
use std::thread::{self, ThreadId};

/// What a mutex guards is replaced as a whole, so it is intact even if a thread panicked while holding it.
pub fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One thread at a time. The one whose turn it is may take another, so what it calls can call back.
#[derive(Default)]
pub struct Turns {
    current: Mutex<Option<(ThreadId, usize)>>,
    is_free: Condvar,
}

/// Has to be dropped by the thread that took it.
pub struct Turn<'a>(&'a Turns, PhantomData<*const ()>);

impl Turns {
    pub fn take(&self) -> Turn<'_> {
        let me = thread::current().id();
        let is_taken = |current: &mut Option<(ThreadId, _)>| current.is_some_and(|c| c.0 != me);
        let waited = self.is_free.wait_while(lock(&self.current), is_taken);
        let mut current = waited.unwrap_or_else(PoisonError::into_inner);
        *current = Some((me, current.map_or(0, |(_, count)| count) + 1));
        Turn(self, PhantomData)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut current = lock(&self.0.current);
        *current = current
            .map(|(thread, count)| (thread, count - 1))
            .filter(|&(_, count)| count > 0);
        if current.is_none() {
            self.0.is_free.notify_one();
        }
    }
}

/// A value that is swapped as a whole. Readers keep the one they got for as long as they like.
pub struct Shared<T>(RwLock<Arc<T>>);

impl<T> Shared<T> {
    pub fn new(value: T) -> Self {
        Self(RwLock::new(Arc::new(value)))
    }

    pub fn get(&self) -> Arc<T> {
        Arc::clone(&self.0.read().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn set(&self, value: Arc<T>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = value;
    }
}

type Listener<T> = Arc<dyn Fn(&Arc<T>) + Send + Sync>;

/// Everybody who wants to know when something changed, in the order in which they asked.
pub struct Listeners<T> {
    /// What they listen to, for the log.
    subject: &'static str,
    all: RwLock<Vec<Listener<T>>>,
}

impl<T> Listeners<T> {
    pub fn new(subject: &'static str) -> Self {
        Self {
            subject,
            all: RwLock::default(),
        }
    }

    pub fn add(&self, listener: impl Fn(&Arc<T>) + Send + Sync + 'static) {
        let mut listeners = self.all.write().unwrap_or_else(PoisonError::into_inner);
        listeners.push(Arc::new(listener));
    }

    /// `newest` is asked again for each of them. A listener that panics does not stop the others or the caller.
    pub fn tell(&self, newest: impl Fn() -> Arc<T>) {
        let listeners = self
            .all
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        for listener in listeners {
            let value = newest();
            if let Err(panic) = catch_unwind(AssertUnwindSafe(|| listener(&value))) {
                let fixed = panic.downcast_ref::<&str>().copied();
                let reason = fixed.or(panic.downcast_ref::<String>().map(String::as_str));
                let reason = reason.unwrap_or("no reason given");
                crate::log::error(format_args!("A {} listener failed: {reason}", self.subject));
            }
        }
    }
}

/// Says that somebody no longer wants what is being done. Whoever does it looks now and then.
#[derive(Debug, Default)]
pub struct Cancellation(AtomicBool);

impl Cancellation {
    /// Whether this was the first time.
    pub fn cancel(&self) -> bool {
        !self.0.swap(true, Ordering::AcqRel)
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}
