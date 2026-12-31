//! What the editor uses of Windows, declared by the editor itself: the functions of its
//! libraries, their structures and numbers, and the interfaces of its objects. They have
//! the names of Windows, so that its documentation explains them, and only what the
//! editor uses is here, as the compiler reports the rest.
//!
//! The lists in the files beside this one say what there is, and the macros make Rust of
//! them. An argument that may be left out is an `Option`, a truth is a `bool`, an object is
//! a reference, and what a function answers is a `Result` where it can fail, with the error
//! of the standard library.
#![allow(
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    reason = "the names of Windows"
)]
#![allow(
    clippy::too_many_arguments,
    clippy::upper_case_acronyms,
    reason = "the functions and names of Windows are as they are"
)]
#![allow(
    clippy::wildcard_imports,
    reason = "the lists are one module in several files"
)]

#[macro_use]
mod macros;

mod automation;
mod base;
mod com;
mod files;
mod fonts;
#[cfg(test)]
mod for_tests;
mod graphics;
mod input;
mod network;
mod pictures;
mod shell;
mod system;
mod window;

use std::ffi::{c_char, c_void};
use std::io::Result;
use std::ptr::{null, null_mut, without_provenance, without_provenance_mut};

pub(crate) use automation::*;
pub(crate) use base::*;
pub(crate) use com::*;
pub(crate) use files::*;
pub(crate) use fonts::*;
#[cfg(test)]
pub(crate) use for_tests::*;
pub(crate) use graphics::*;
pub(crate) use input::*;
pub(crate) use macros::{objects, w};
pub(crate) use network::*;
pub(crate) use pictures::*;
pub(crate) use shell::*;
pub(crate) use system::*;
pub(crate) use window::*;

#[cfg(test)]
mod tests;
