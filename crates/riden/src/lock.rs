#[cfg(unix)]
pub use unix::PortLock;
#[cfg(windows)]
pub use windows::PortLock;

#[cfg(unix)]
mod unix {
    use std::io;
    use std::os::fd::RawFd;
    use std::thread;
    use std::time::{Duration, Instant};

    use crate::error::{Error, Result};

    /// How often a waiter checks for a free lock. Kept short: the lock is only
    /// ever free for a short moment when another process polls continuously.
    const POLL_INTERVAL: Duration = Duration::from_millis(2);

    /// Advisory `flock(2)` lock on an open file descriptor.
    ///
    /// The lock belongs to the open file description, so two descriptors opened
    /// separately (in one process or in two) exclude each other, and the kernel
    /// drops the lock when the descriptor is closed or the process dies.
    pub struct PortLock {
        fd: RawFd,
    }

    impl PortLock {
        /// The descriptor must stay open for as long as this value is used.
        pub fn new(fd: RawFd) -> Self {
            PortLock { fd }
        }

        /// Takes the exclusive lock, polling every 2 ms because `flock` has no
        /// timeout of its own.
        pub fn acquire(&self, timeout: Duration) -> Result<()> {
            let deadline = Instant::now() + timeout;
            loop {
                // SAFETY: flock only reads the descriptor number; a closed
                // descriptor makes it fail with EBADF, which is reported below.
                if unsafe { libc::flock(self.fd, libc::LOCK_EX | libc::LOCK_NB) } == 0 {
                    return Ok(());
                }
                let err = io::Error::last_os_error();
                match err.kind() {
                    io::ErrorKind::WouldBlock => {}
                    io::ErrorKind::Interrupted => continue,
                    _ => return Err(Error::Io(err)),
                }
                if Instant::now() >= deadline {
                    return Err(Error::Busy(timeout));
                }
                thread::sleep(POLL_INTERVAL);
            }
        }

        pub fn release(&self) -> Result<()> {
            // SAFETY: see `acquire`.
            if unsafe { libc::flock(self.fd, libc::LOCK_UN) } == 0 {
                Ok(())
            } else {
                Err(Error::Io(io::Error::last_os_error()))
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::fs::File;
        use std::os::fd::AsRawFd;
        use std::sync::mpsc;

        fn temp_file(name: &str) -> std::path::PathBuf {
            let path =
                std::env::temp_dir().join(format!("riden-lock-{}-{name}", std::process::id()));
            File::create(&path).unwrap();
            path
        }

        #[test]
        fn second_holder_times_out_then_succeeds_after_release() {
            let path = temp_file("a");
            let first = File::open(&path).unwrap();
            let second = File::open(&path).unwrap();
            let l1 = PortLock::new(first.as_raw_fd());
            let l2 = PortLock::new(second.as_raw_fd());

            l1.acquire(Duration::from_secs(1)).unwrap();
            assert!(matches!(
                l2.acquire(Duration::from_millis(50)),
                Err(Error::Busy(_))
            ));
            l1.release().unwrap();
            l2.acquire(Duration::from_millis(50)).unwrap();
            l2.release().unwrap();
            std::fs::remove_file(path).unwrap();
        }

        #[test]
        fn two_threads_are_serialized() {
            let path = temp_file("b");
            let (tx, rx) = mpsc::channel();

            let handles: Vec<_> = (0..2)
                .map(|id| {
                    let path = path.clone();
                    let tx = tx.clone();
                    thread::spawn(move || {
                        let file = File::open(&path).unwrap();
                        let lock = PortLock::new(file.as_raw_fd());
                        lock.acquire(Duration::from_secs(5)).unwrap();
                        tx.send((id, "enter")).unwrap();
                        thread::sleep(Duration::from_millis(100));
                        tx.send((id, "leave")).unwrap();
                        lock.release().unwrap();
                    })
                })
                .collect();
            drop(tx);
            for h in handles {
                h.join().unwrap();
            }

            // Critical sections must not overlap: enter/leave strictly alternate
            // and belong to the same thread.
            let events: Vec<_> = rx.iter().collect();
            assert_eq!(events.len(), 4);
            assert_eq!(events[0].1, "enter");
            assert_eq!(events[1], (events[0].0, "leave"));
            assert_eq!(events[2].1, "enter");
            assert_eq!(events[3], (events[2].0, "leave"));
            std::fs::remove_file(path).unwrap();
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::time::Duration;

    use crate::error::Result;

    /// Does nothing: Windows opens a COM port exclusively, so no other process
    /// can be using it while this one holds it, and there is nothing to take
    /// turns on. Kept so that the transport has the same shape on both systems.
    #[derive(Default)]
    pub struct PortLock;

    impl PortLock {
        pub fn new() -> Self {
            PortLock
        }

        pub fn acquire(&self, _timeout: Duration) -> Result<()> {
            Ok(())
        }

        pub fn release(&self) -> Result<()> {
            Ok(())
        }
    }
}
