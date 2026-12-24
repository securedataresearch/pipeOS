//! What the dashboard does when it is told to stop (#432). Every planned
//! restart of a box stops its services first, whether it is for an update,
//! for going back, for a backup that was brought back, or typed over ssh. So
//! this is where `pipeos.local` is handed on, once, for all of them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use crate::boxes::Boxes;

static TOLD_TO: AtomicBool = AtomicBool::new(false);

extern "C" fn told_to(_: libc::c_int) {
    TOLD_TO.store(true, Ordering::SeqCst);
}

/// Has the box say that it is leaving before it stops, which takes a few
/// seconds at most ([`Boxes::leave`]).
#[allow(unsafe_code)]
pub(super) fn serve(boxes: Arc<Boxes>) {
    let handler = told_to as extern "C" fn(libc::c_int);
    // SAFETY: the handler only stores to an atomic, which a signal handler
    // may do.
    unsafe { libc::signal(libc::SIGTERM, handler as libc::sighandler_t) };
    thread::spawn(move || {
        while !TOLD_TO.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(100));
        }
        boxes.leave();
        // SAFETY: the signal is given back its usual meaning, which is to end
        // the program, and raised again.
        unsafe {
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            libc::raise(libc::SIGTERM);
        }
    });
}
