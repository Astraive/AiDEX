//! The Oh My Pi runtime a bundle can carry: which release files are accepted
//! ([`lock`]), how they reach the local cache ([`fetch`]), and how they enter a bundle
//! ([`payload`]).

pub mod fetch;
pub mod lock;
pub mod payload;
