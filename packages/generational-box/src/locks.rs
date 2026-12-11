//! The locks behind [`SyncStorage`](crate::SyncStorage) and [`Owner`](crate::Owner).
//!
//! wasm32 without the `atomics` target feature runs on one thread, so a lock there only has to
//! catch re-entrant borrows. parking_lot's thread parking, word locks and hash tables never run in
//! that case but would still be linked, about 4 KB of wasm, so it gets a `Cell` instead.

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "atomics"))))]
pub(crate) use parking_lot::{RawMutex, RawRwLock};

#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
pub(crate) use single_threaded::{RawMutex, RawRwLock};

pub(crate) type Mutex<T> = lock_api::Mutex<RawMutex, T>;
pub(crate) type RwLock<T> = lock_api::RwLock<RawRwLock, T>;
pub(crate) type RwLockReadGuard<'a, T> = lock_api::RwLockReadGuard<'a, RawRwLock, T>;
pub(crate) type RwLockWriteGuard<'a, T> = lock_api::RwLockWriteGuard<'a, RawRwLock, T>;
pub(crate) type MappedRwLockReadGuard<'a, T> = lock_api::MappedRwLockReadGuard<'a, RawRwLock, T>;
pub(crate) type MappedRwLockWriteGuard<'a, T> = lock_api::MappedRwLockWriteGuard<'a, RawRwLock, T>;

#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
mod single_threaded {
    use std::cell::Cell;

    /// Blocking on a held lock can never succeed with one thread, so it panics instead.
    const DEADLOCK: &str =
        "the lock is already held, and this target has no other thread to release it";

    pub struct RawMutex {
        locked: Cell<bool>,
    }

    // SAFETY: without the atomics target feature, wasm32 cannot start a second thread, so the
    // `Cell` is never accessed concurrently.
    unsafe impl Sync for RawMutex {}

    unsafe impl lock_api::RawMutex for RawMutex {
        #[allow(clippy::declare_interior_mutable_const)]
        const INIT: Self = Self {
            locked: Cell::new(false),
        };
        type GuardMarker = lock_api::GuardSend;

        fn lock(&self) {
            assert!(self.try_lock(), "{DEADLOCK}");
        }

        fn try_lock(&self) -> bool {
            !self.locked.replace(true)
        }

        unsafe fn unlock(&self) {
            self.locked.set(false);
        }

        fn is_locked(&self) -> bool {
            self.locked.get()
        }
    }

    /// The number of readers, or -1 while a writer holds the lock.
    pub struct RawRwLock {
        state: Cell<isize>,
    }

    // SAFETY: as for `RawMutex`.
    unsafe impl Sync for RawRwLock {}

    unsafe impl lock_api::RawRwLock for RawRwLock {
        #[allow(clippy::declare_interior_mutable_const)]
        const INIT: Self = Self {
            state: Cell::new(0),
        };
        type GuardMarker = lock_api::GuardSend;

        fn lock_shared(&self) {
            assert!(self.try_lock_shared(), "{DEADLOCK}");
        }

        fn try_lock_shared(&self) -> bool {
            let readers = self.state.get();
            if readers < 0 {
                return false;
            }
            self.state.set(readers + 1);
            true
        }

        unsafe fn unlock_shared(&self) {
            self.state.set(self.state.get() - 1);
        }

        fn lock_exclusive(&self) {
            assert!(self.try_lock_exclusive(), "{DEADLOCK}");
        }

        fn try_lock_exclusive(&self) -> bool {
            if self.state.get() != 0 {
                return false;
            }
            self.state.set(-1);
            true
        }

        unsafe fn unlock_exclusive(&self) {
            self.state.set(0);
        }

        fn is_locked(&self) -> bool {
            self.state.get() != 0
        }
    }
}
