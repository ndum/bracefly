//! Running a program and stopping it at breakpoints.
//!
//! The editor debugs nothing itself. For nearly every language there is a free
//! debugger that speaks the Debug Adapter Protocol, which the user installs.
//! [`client`] is a talk with one, in the messages of [`json`] that [`wire`]
//! cuts out of the stream of a [`line`].

pub(crate) mod client;
pub(crate) mod debuggers;
pub mod line;
#[cfg(test)]
pub(crate) mod peer;
pub(crate) mod plan;
pub(crate) mod projects;
#[cfg(test)]
mod real;
pub(crate) mod runs;
pub(crate) mod start;
pub(crate) mod wire;
