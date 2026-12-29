//! Live reload for Mara apps while developing.
//!
//! The `mara-dev` program watches the sources, builds with cargo while the old
//! window stays open, then starts the new process where the old one was and only
//! then closes the old one. No dynamic libraries are involved.
//!
//! This library holds what that program and the `mara` facade (feature `dev`)
//! share: the file [`watch`]er, the reading of [`tweak`] literals, and the
//! [`proto`]col and [`client`] between a running app and its supervisor.
//!
//! An app does not use this crate directly; see `mara::live`, `mara::tweak!`
//! and `cx.keep` in the guide.

pub mod client;
pub mod os;
pub mod proto;
pub mod tweak;
pub mod watch;

#[cfg(test)]
mod testutil;
