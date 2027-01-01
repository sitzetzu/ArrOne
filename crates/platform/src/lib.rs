//! Operating system access.

#[cfg(windows)]
mod dpapi;
#[cfg(windows)]
pub use dpapi::Dpapi;

mod logging;
mod paths;
pub use logging::init_logging;
pub use paths::{data_dir, is_network_drive, system_folders};
