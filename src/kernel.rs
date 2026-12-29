//! Native subset of WIN31/CORE/KERNEL used by the desktop and its applications.
//!
//! The original local handle allocator and huge-buffer transfer loops run here.
//! Their backing stores are Rust allocations and macOS files. There is no DOS
//! process, emulated segment register or selector address in the public API.

mod files;
mod handles;

pub(crate) use files::{create_file, unchanged};
pub use files::{read_file, write_file};
pub use handles::{Handle, HandleTable};
