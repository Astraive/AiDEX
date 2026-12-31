use std::sync::{Mutex, MutexGuard, PoisonError};

/// Lock `mutex`, also after a thread panicked while it held it.
pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
