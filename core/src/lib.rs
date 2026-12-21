//! AppsManager core.
//!
//! Everything that reads or changes the system lives here, deliberately free of any
//! dependency on Tauri or on a UI. Three reasons: this crate's tests run on a machine
//! with no graphics stack and no WebKit, the same logic can back a command-line
//! interface, and the boundary makes it obvious that safety decisions are never
//! entangled with presentation.
//!
//! The shape of the crate follows the trait in [`backend`]: one implementation per
//! package manager, all of them interchangeable to callers.

pub mod backend;
pub mod cmd;
pub mod dev_tools;
pub mod exec;
pub mod model;
pub mod runtime;
pub mod safety;
pub mod usage;

pub use backend::{PackageBackend, Registry};
pub use dev_tools::*;
pub use model::*;
