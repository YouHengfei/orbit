//! Process-wide environment isolation for `orbit-tui` integration tests.
//!
//! Each test binary that includes this module gets its own lock. Writers take an
//! exclusive guard and restore the previous value on drop, including when a test
//! panics. Readers take a shared guard so they cannot observe another test's
//! override. Poisoned locks are recovered so one failing test does not cascade.

use std::ffi::{OsStr, OsString};
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

static ENV_LOCK: RwLock<()> = RwLock::new(());

/// Hold while a test reads process environment or global Orbit config derived from it.
pub fn read_env() -> RwLockReadGuard<'static, ()> {
    ENV_LOCK
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn write_env() -> RwLockWriteGuard<'static, ()> {
    ENV_LOCK
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Overrides one process environment variable for the lifetime of the guard.
pub struct EnvGuard {
    key: &'static str,
    old: Option<OsString>,
    _lock: RwLockWriteGuard<'static, ()>,
}

impl EnvGuard {
    /// Set `key` to `value` until this guard is dropped.
    pub fn set(key: &'static str, value: impl AsRef<OsStr>) -> Self {
        let lock = write_env();
        let old = std::env::var_os(key);
        // SAFETY: writers hold ENV_LOCK exclusively, and readers hold it shared,
        // so no other thread in this binary can observe or mutate the environment
        // concurrently.
        unsafe {
            std::env::set_var(key, value);
        }
        Self {
            key,
            old,
            _lock: lock,
        }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        // SAFETY: `_lock` is still held for the duration of `Drop::drop`.
        unsafe {
            match &self.old {
                Some(val) => std::env::set_var(self.key, val),
                None => std::env::remove_var(self.key),
            }
        }
    }
}
