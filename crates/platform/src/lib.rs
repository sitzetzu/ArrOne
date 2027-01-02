//! Operating system access.

#[cfg(windows)]
mod dpapi;
#[cfg(windows)]
pub use dpapi::Dpapi;

#[cfg(windows)]
mod broker;
#[cfg(windows)]
pub use broker::{
    ask_broker, grant_local_service, program_data, program_files, restart_service,
    restrict_to_admins, serve_one, unzip,
};

mod logging;
mod paths;
pub use logging::init_logging;
pub use paths::{data_dir, is_network_drive, system_folders};
