// Reading and changing the system: audio, radios, Bluetooth, brightness,
// memory and network, running apps and their windows.

pub mod apps;
pub mod audio;
pub mod bluetooth;
pub mod brightness;
pub mod policy;
pub mod procinfo;
pub mod radios;
pub mod sysinfo;

/// The Windows folder, usually `C:\Windows`.
pub fn windows_dir() -> String {
    std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string())
}

/// The text in a UTF-16 buffer Windows filled, up to its first null.
pub fn wide_str(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}
