#![forbid(unsafe_code)]

pub mod battlenet;
mod directory;
pub mod epic;
mod error;
pub mod files;
pub mod health;
mod launched;
mod registry_kind;
pub mod riot;
mod running;
pub mod steam;

pub use directory::{AccountRef, Directory, GameRef};
pub use error::AdapterError;
pub use launched::Launched;
pub use registry_kind::unclear_value;
