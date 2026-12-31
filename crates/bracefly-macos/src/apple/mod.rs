//! What the editor uses of macOS, declared by the editor itself: the classes of its
//! objects with their methods, the functions of its libraries, and their structures and
//! numbers. They have the names of macOS, so that its documentation explains them, and
//! only what the editor uses is here, as the compiler reports the rest.
//!
//! The lists in the files beside this one say what there is. For the objects, macros make
//! Rust of them: a message is called as its method is, with `_` in the place of each colon
//! between two parts of the name, an object is a reference, [`Retained`] holds one, and what
//! can be missing is an `Option`. The functions of C stand in blocks of Rust's own, where
//! `safe` says that no call with such arguments does harm.
//!
//! On other systems only the tests build this module. The part that sends messages and makes
//! classes then runs on something that stands for the runtime of Objective-C.
#![allow(
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    reason = "the names of macOS"
)]
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::upper_case_acronyms,
    clippy::used_underscore_items,
    reason = "the functions and names of macOS are as they are"
)]
#![allow(
    clippy::wildcard_imports,
    reason = "the lists are one module in several files"
)]

#[macro_use]
mod macros;

mod accessibility;
mod app_kit;
mod block;
mod core_foundation;
mod core_graphics;
mod core_text;
mod foundation;
mod metal;
mod own;
mod runtime;
mod services;
#[cfg_attr(not(target_os = "macos"), path = "stand_in.rs")]
mod system;
mod values;

#[cfg(test)]
pub(crate) mod tests;

pub(crate) use accessibility::*;
pub(crate) use app_kit::*;
pub(crate) use block::*;
pub(crate) use core_foundation::*;
pub(crate) use core_graphics::*;
pub(crate) use core_text::*;
pub(crate) use foundation::*;
pub(crate) use metal::*;
pub(crate) use own::*;
pub(crate) use runtime::*;
pub(crate) use services::*;
pub(crate) use values::*;

pub(crate) use macros::{own_class, sel};
// What the first of them is made of.
pub(crate) use macros::{
    answer, extends, name, own_functions, own_methods, send, sign_of_thread, types,
};
