//! Lets a `_wake` waiter say that it was told to end, which is how Claude ends a
//! hook at its `timeout`. The handler only raises a flag; the waiter reads it,
//! writes its line and then dies of the signal as it would have without this.
//! Windows ends a hook with no signal, so there nothing is ever raised.

#[cfg(unix)]
mod os {
    use std::sync::atomic::{AtomicBool, Ordering};

    static RAISED: AtomicBool = AtomicBool::new(false);

    extern "C" fn note(_: libc::c_int) {
        RAISED.store(true, Ordering::SeqCst);
    }

    pub fn watch() {
        // SAFETY: the handler stores to an atomic and does nothing else.
        unsafe {
            libc::signal(libc::SIGTERM, note as *const () as libc::sighandler_t);
        }
    }

    pub fn raised() -> bool {
        RAISED.load(Ordering::SeqCst)
    }

    pub fn die() {
        // SAFETY: restoring the default disposition and raising in this process.
        unsafe {
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            libc::raise(libc::SIGTERM);
        }
    }
}

#[cfg(not(unix))]
mod os {
    pub fn watch() {}

    pub fn raised() -> bool {
        false
    }

    pub fn die() {}
}

pub use os::{die, raised, watch};
