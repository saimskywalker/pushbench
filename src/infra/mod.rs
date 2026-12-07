//! Everything that touches the outside world: config and template files, the history
//! file, `xcrun simctl` and `adb`, and HTTPS to Google and Apple.

pub mod config_file;
pub mod device;
pub mod history;
pub mod send;
pub mod templates;
