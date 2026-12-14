//! An application can define a topic policy using only this library's public API.
//!
//! ```
//! use policy_library::{Policy, Topic};
//! struct Billing;
//! impl Policy for Billing { const PREFIX: &'static [u8] = b"billing/"; }
//! assert!(Topic::<Billing>::check(b"billing/paid").is_some());
//! assert!(Topic::<Billing>::check(b"app/paid").is_none());
//! ```
//!
//! Two policies with the same prefix remain distinct.
//! ```compile_fail,E0308
//! use policy_library::{Audit, Logs, Publisher, Topic};
//! fn send(audit: &Publisher<Audit>, topic: Topic<'_, Logs>) {
//!     audit.publish(topic, b"hit");
//! }
//! ```
//!
//! Defining a policy does not supply a publisher.
//! ```compile_fail,E0423
//! use policy_library::{Policy, Publisher};
//! struct All;
//! impl Policy for All { const PREFIX: &'static [u8] = b""; }
//! let forged = Publisher::<All>(|_, _| true, std::marker::PhantomData);
//! ```

use std::marker::PhantomData;

pub trait Policy {
    const PREFIX: &'static [u8];
}

pub struct Logs;
pub struct Audit;
pub struct Errors;

impl Policy for Logs {
    const PREFIX: &'static [u8] = b"app/";
}

impl Policy for Audit {
    const PREFIX: &'static [u8] = b"app/";
}

impl Policy for Errors {
    const PREFIX: &'static [u8] = b"app/errors/";
}

#[inline(never)]
fn has_prefix(raw: &[u8], prefix: &[u8]) -> bool {
    raw.starts_with(prefix)
}

#[repr(transparent)]
pub struct Topic<'a, P>(&'a [u8], PhantomData<P>);

impl<'a, P: Policy> Topic<'a, P> {
    pub fn check(raw: &'a [u8]) -> Option<Self> {
        has_prefix(raw, P::PREFIX).then_some(Self(raw, PhantomData))
    }
}

pub struct Publisher<P>(fn(&[u8], &[u8]) -> bool, PhantomData<P>);

impl<P: Policy> Publisher<P> {
    pub fn publish(&self, topic: Topic<'_, P>, data: &[u8]) -> bool {
        (self.0)(topic.0, data)
    }
}

// Model what a compiler could emit after checking both requested policies.
const fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

fn both<A: Policy, B: Policy>(raw: &[u8]) -> bool {
    has_prefix(raw, A::PREFIX)
        && (const { same_bytes(A::PREFIX, B::PREFIX) } || has_prefix(raw, B::PREFIX))
}

#[inline(never)]
pub fn same_rule(raw: &[u8]) -> bool {
    both::<Logs, Audit>(raw)
}

#[inline(never)]
pub fn changed_rule(raw: &[u8]) -> bool {
    both::<Logs, Errors>(raw)
}

#[test]
fn alias_preserves_identity() {
    type App = Logs;
    let publisher = Publisher::<Logs>(
        |topic, data| topic == b"app/grep" && data == b"hit",
        PhantomData,
    );
    let name = Topic::<App>::check(b"app/grep").unwrap();
    assert!(publisher.publish(name, b"hit"));
}

#[test]
fn both_rules_must_accept_the_same_bytes() {
    assert!(same_rule(b"app/grep"));
    assert!(!changed_rule(b"app/grep"));
    assert!(changed_rule(b"app/errors/grep"));
    assert!(!same_rule(b"other/grep"));
}
