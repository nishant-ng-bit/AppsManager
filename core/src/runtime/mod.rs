//! Backends for things that *run*, as opposed to things that are merely installed.
//!
//! Separated from `backend` because the distinction is real: a package has versions and a
//! disk footprint, whereas a service or a container has runtime state, an uptime, and the
//! enable/disable controls that motivated the whole capability system. They implement the
//! same [`crate::backend::PackageBackend`] trait so the interface treats them uniformly.

pub mod container;
pub mod systemd;
