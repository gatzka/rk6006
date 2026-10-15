//! Port sharing on a real tty device (a pty), without hardware.
//!
//! Regression test: the `serialport` crate takes its own `flock` when it
//! opens a port, which used to make a second process fail to open the port
//! whenever the first one was in the middle of an exchange.
//!
//! Unix only: a pty and `flock` do not exist on Windows, where the port is
//! opened exclusively.

#![cfg(unix)]

use std::ffi::CStr;
use std::os::fd::{FromRawFd, OwnedFd};
use std::thread;
use std::time::{Duration, Instant};

use riden::{Error, SerialTransport, Transport};

/// A pty pair; the master end stays open so the slave path is usable.
fn pty() -> (OwnedFd, String) {
    unsafe {
        let master = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        assert!(master >= 0, "posix_openpt");
        assert_eq!(libc::grantpt(master), 0);
        assert_eq!(libc::unlockpt(master), 0);
        let mut buf = [0 as libc::c_char; 128];
        assert_eq!(libc::ptsname_r(master, buf.as_mut_ptr(), buf.len()), 0);
        let name = CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
        (OwnedFd::from_raw_fd(master), name)
    }
}

fn open(path: &str) -> riden::Result<SerialTransport> {
    SerialTransport::open(
        path,
        115_200,
        Duration::from_millis(200),
        Duration::from_secs(2),
    )
}

#[test]
fn a_second_open_works_while_the_first_is_idle() {
    let (_master, path) = pty();
    let mut a = open(&path).unwrap();
    let mut b = open(&path).unwrap();
    // Both can take turns locking.
    a.lock(Duration::from_millis(200)).unwrap();
    a.unlock().unwrap();
    b.lock(Duration::from_millis(200)).unwrap();
    b.unlock().unwrap();
}

#[test]
fn locking_excludes_the_other_user() {
    let (_master, path) = pty();
    let mut a = open(&path).unwrap();
    let mut b = open(&path).unwrap();
    a.lock(Duration::from_millis(200)).unwrap();
    assert!(matches!(
        b.lock(Duration::from_millis(50)),
        Err(Error::Busy(_))
    ));
    a.unlock().unwrap();
    b.lock(Duration::from_millis(50)).unwrap();
}

#[test]
fn opening_waits_for_a_lock_holder_instead_of_failing() {
    let (_master, path) = pty();
    let mut a = open(&path).unwrap();
    a.lock(Duration::from_millis(200)).unwrap();

    let releaser = thread::spawn(move || {
        thread::sleep(Duration::from_millis(150));
        a.unlock().unwrap();
        a // keep the port open until the end of the test
    });
    let started = Instant::now();
    let b = open(&path).expect("open must wait for the lock holder, not fail");
    assert!(started.elapsed() >= Duration::from_millis(100));
    drop(b);
    drop(releaser.join().unwrap());
}

#[test]
fn a_lock_that_never_comes_free_is_reported_as_busy() {
    let (_master, path) = pty();
    let mut a = open(&path).unwrap();
    a.lock(Duration::from_millis(200)).unwrap();
    let r = SerialTransport::open(
        &path,
        115_200,
        Duration::from_millis(200),
        Duration::from_millis(100),
    );
    assert!(matches!(r, Err(Error::Busy(_))));
}
