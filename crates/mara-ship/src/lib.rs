//! Packaging, Windows PE resource embedding, installers, and release signing for Mara apps.

pub mod build;
pub mod config;
pub mod icon;
pub mod installer;
pub mod linux;
pub mod manifest;
pub mod pe_inspect;
pub mod scaffold;
pub mod signing;
pub mod version;
pub mod winres;
