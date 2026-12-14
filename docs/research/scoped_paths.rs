//! Two declarations share one matcher. A callback models the host's decision.
//!
//! A Logs check cannot satisfy an Audit directory.
//! ```compile_fail,E0308
//! use scoped_paths::{Audit, Directory, Logs, Name};
//! let name = Name::<Logs>::check(b"api/hits.log").unwrap();
//! let audit = Directory::<Audit>::new(|_| true);
//! audit.open(name);
//! ```
//!
//! The check borrows the original bytes until the last use.
//! ```compile_fail,E0506
//! use scoped_paths::{Directory, Logs, Name};
//! let mut bytes = *b"api/hits.log";
//! let name = Name::<Logs>::check(&bytes).unwrap();
//! bytes[0] = b'.';
//! Directory::<Logs>::new(|_| true).open(name);
//! ```

use std::marker::PhantomData;

#[derive(Clone, Copy)]
pub enum Logs {}
#[derive(Clone, Copy)]
pub enum Audit {}

// Only the two scopes in this experiment share the rule "*/*.log".
pub trait LogScope {}
impl LogScope for Logs {}
impl LogScope for Audit {}

fn component(s: &[u8]) -> bool {
    !s.is_empty() && s[0] != b'.' && !s.contains(&0) && !s.contains(&b'/')
}

#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Name<'a, S>(&'a [u8], PhantomData<S>);

impl<'a, S: LogScope> Name<'a, S> {
    pub fn check(raw: &'a [u8]) -> Option<Self> {
        log_name(raw).then_some(Self(raw, PhantomData))
    }
}

fn log_name(raw: &[u8]) -> bool {
    let Some(path) = raw.strip_suffix(b".log") else {
        return false;
    };
    let Some(slash) = path.iter().position(|&b| b == b'/') else {
        return false;
    };
    component(&path[..slash]) && component(&path[slash + 1..])
}

type Host = fn(&[u8]) -> bool;

#[repr(transparent)]
pub struct Directory<S>(Host, PhantomData<S>);

impl<S> Directory<S> {
    pub fn new(host: Host) -> Self {
        Self(host, PhantomData)
    }

    pub fn open(&self, name: Name<'_, S>) -> bool {
        (self.0)(name.0)
    }
}

#[inline(never)]
pub fn checked(dir: Directory<Logs>, name: Name<'_, Logs>) -> bool {
    dir.open(name)
}

#[inline(never)]
pub fn plain(host: Host, raw: &[u8]) -> bool {
    host(raw)
}

#[test]
fn same_name_distinct_decisions() {
    let raw = b"api/hits.log";
    let name = Name::<Logs>::check(raw).unwrap();
    assert_eq!(name.0.as_ptr(), raw.as_ptr());
    assert_eq!(size_of_val(&name), size_of::<&[u8]>());
    let first = Directory::<Logs>::new(|bytes| bytes == b"api/hits.log");
    let second = Directory::<Logs>::new(|_| false);
    assert!(first.open(name));
    assert!(!second.open(name));

    let audit = Directory::<Audit>::new(|_| true);
    assert!(audit.open(Name::<Audit>::check(raw).unwrap()));
}

#[test]
fn reject_invalid_names() {
    for raw in [
        b"api/hits.txt".as_slice(),
        b"hits.log",
        b"api/old/hits.log",
        b"../hits.log",
        b"/hits.log",
        b"api/.log",
        b"api/.hidden.log",
        b"api/h\0its.log",
    ] {
        assert!(Name::<Logs>::check(raw).is_none());
    }
}

#[inline(never)]
pub fn one_scope(raw: &[u8]) -> bool {
    Name::<Logs>::check(raw).is_some()
}

#[inline(never)]
pub fn both_scopes(raw: &[u8]) -> bool {
    Name::<Logs>::check(raw).is_some() && Name::<Audit>::check(raw).is_some()
}
