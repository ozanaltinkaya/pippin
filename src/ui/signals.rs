//! SIGTERM and SIGINT end the viewer the way closing its window does, so
//! the Mac is told the session is over. Killed outright, the process closes
//! its control connection without the reset `Session::shutdown` sends, and
//! the Mac keeps streaming to the dead session until its own timeout; a new
//! connection in the meantime gets no usable video. The tray stops sessions
//! with SIGTERM.
//!
//! The handler only writes a byte to a pipe; a thread turns it into an
//! event-loop wake-up. A second signal exits at once, in case the clean
//! path hangs.

use std::sync::atomic::{AtomicI32, Ordering};

use winit::event_loop::EventLoopProxy;

/// Write end of the pipe, for the handler.
static PIPE: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_signal(_: libc::c_int) {
    let fd = PIPE.load(Ordering::Relaxed);
    if fd >= 0 {
        // SAFETY: write is async-signal-safe; a full pipe just drops it.
        unsafe {
            libc::write(fd, [1u8].as_ptr().cast(), 1);
        }
    }
}

/// Calls `stop` on the first SIGTERM or SIGINT; exits on the second.
pub fn forward<T: 'static + Send>(proxy: EventLoopProxy<T>, stop: impl Fn() -> T + Send + 'static) {
    if PIPE.load(Ordering::Relaxed) >= 0 {
        return;
    }
    let mut fds = [0; 2];
    // SAFETY: fds has room for the two descriptors pipe2 returns.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } != 0 {
        tracing::warn!("no pipe for signals: {}", std::io::Error::last_os_error());
        return;
    }
    let [read, write] = fds;
    // Reads block; only the handler's end must not.
    // SAFETY: plain fcntl on a descriptor we own.
    unsafe {
        libc::fcntl(read, libc::F_SETFL, 0);
    }
    PIPE.store(write, Ordering::Relaxed);
    let spawned = std::thread::Builder::new().name("signals".into()).spawn(move || {
        let mut byte = 0u8;
        let mut stopping = false;
        // SAFETY: reading one byte into a local from our own pipe.
        while unsafe { libc::read(read, (&raw mut byte).cast(), 1) } == 1 {
            if stopping {
                std::process::exit(130);
            }
            stopping = true;
            tracing::debug!("asked to stop; ending the session");
            let _ = proxy.send_event(stop());
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("no signal thread: {e}");
        return;
    }
    for sig in [libc::SIGTERM, libc::SIGINT] {
        // SAFETY: installs a handler that only does an async-signal-safe
        // write; SA_RESTART keeps other threads' syscalls going.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = on_signal as *const () as usize;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(sig, &action, std::ptr::null_mut());
        }
    }
}
