//! Operating system access.

#[cfg(windows)]
mod dpapi;
#[cfg(windows)]
pub use dpapi::Dpapi;

mod logging;
pub use logging::init_logging;
