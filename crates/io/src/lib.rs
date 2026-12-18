//! I/O adapters for lugsnap.
//!
//! The modules cover strict layered configuration, bounded image codecs,
//! screenshot export and XDG path resolution, and shell-free process execution.
//! No Slint or editor-rendering dependency is present here.

#![forbid(unsafe_code)]

pub mod config;
pub mod export;
pub mod image;
pub mod process;
