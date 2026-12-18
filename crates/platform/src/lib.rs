//! Linux/Wayland platform adapters for lugsnap.
//!
//! This crate isolates compositor capture, external tool execution adapters
//! (`wl-copy`, `tesseract`), and desktop editor launch/IPC from the pure core
//! and the isolated editor engine.

#![forbid(unsafe_code)]

pub mod capture;
pub mod clipboard;
pub mod ipc;
pub mod launcher;
pub mod ocr;
pub mod wayland;
