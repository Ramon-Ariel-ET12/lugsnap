//! Core lugsnap model and application layer.
//!
//! This crate contains only pure logic: domain vocabulary and invariants in
//! [`domain`], plus use cases and port traits in [`application`]. It has no UI,
//! process, filesystem, serialization, or Linux-specific dependencies.

#![forbid(unsafe_code)]

pub mod application;
pub mod domain;
