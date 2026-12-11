//! The operating system and CPU this build of DB Run runs on.
//!
//! Each engine ships a different package (and a different list of versions) per platform, so the
//! catalogs are selected at compile time.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Platform {
    WindowsX64,
    LinuxX64,
    LinuxArm64,
    MacosArm64,
    MacosX64,
}

/// The platform of this build, or `None` when DB Run has no packages for it.
pub const CURRENT: Option<Platform> = if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
    Some(Platform::WindowsX64)
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some(Platform::LinuxX64)
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Some(Platform::LinuxArm64)
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some(Platform::MacosArm64)
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some(Platform::MacosX64)
} else {
    None
};
