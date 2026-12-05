// What the dock shows: pinned apps plus apps with open windows, grouped by
// exe like the taskbar does.

use std::fs;
use std::path::{Path, PathBuf};

use windows::core::{Interface, GUID, HSTRING};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindow, GetWindowLongW, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW,
};

use crate::system::procinfo;

/// One icon on the dock.
#[derive(Clone)]
pub struct DockItem {
    pub name: String,
    /// What to run to launch it (a shortcut or an exe). None for apps that
    /// are only running, not pinned, and whose exe can't be launched directly.
    pub launch: Option<String>,
    /// Lower-case exe path, used to match windows to pins. Empty if unknown
    /// (e.g. a shortcut to a Store app).
    pub exe: String,
    pub windows: Vec<HWND>,
    pub pinned: bool,
}

/// A top-level window that would appear on the taskbar.
pub struct AppWindow {
    pub hwnd: HWND,
    pub exe: String,
    /// For a Store app drawn by the shared host process (Calculator,
    /// Settings, Microsoft Store): its AppUserModelID, the only thing that
    /// says which app it is.
    pub app_id: Option<String>,
}

const STORE_APP_HOST: &str = "applicationframehost.exe";

pub fn is_store_host(exe: &str) -> bool {
    exe.ends_with(STORE_APP_HOST)
}

/// The process id that owns a window.
pub fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

pub fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
    }
}

/// The same rule the taskbar uses for which windows get a button.
fn is_app_window(hwnd: HWND, own_pid: u32) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || is_cloaked(hwnd) {
            return false;
        }
        if window_pid(hwnd) == own_pid {
            return false;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOOLWINDOW.0 != 0 {
            return false;
        }
        let owned = GetWindow(hwnd, GW_OWNER).map(|h| !h.is_invalid()).unwrap_or(false);
        if owned && ex & WS_EX_APPWINDOW.0 == 0 {
            return false;
        }
        if GetWindowTextLengthW(hwnd) == 0 {
            return false;
        }
        !matches!(class_name(hwnd).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }
}

/// Taskbar-style window handles, front-most first (no process lookups).
fn app_hwnds() -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let list = &mut *(lparam.0 as *mut Vec<HWND>);
        list.push(hwnd);
        TRUE
    }
    let mut all: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut Vec<HWND> as isize));
    }
    let own_pid = unsafe { GetCurrentProcessId() };
    all.retain(|h| is_app_window(*h, own_pid));
    all
}

thread_local! {
    /// Store-host window -> its app id, so the lookup runs once per window
    /// (the dock lists windows every second).
    static HOSTED_APP_IDS: std::cell::RefCell<std::collections::HashMap<isize, String>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// The app id of a Store-host window, remembered once found (the frame can
/// open before its app is attached, so a miss is retried next time).
fn hosted_app_id(hwnd: HWND, live: &[HWND]) -> Option<String> {
    HOSTED_APP_IDS.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(id) = c.get(&(hwnd.0 as isize)) {
            return Some(id.clone());
        }
        let id = window_app_id(hwnd)?;
        c.retain(|h, _| live.iter().any(|w| w.0 as isize == *h));
        c.insert(hwnd.0 as isize, id.clone());
        Some(id)
    })
}

/// Taskbar-style windows with their exe, front-most first.
pub fn app_windows() -> Vec<AppWindow> {
    let hwnds = app_hwnds();
    hwnds
        .iter()
        .map(|&hwnd| {
            let exe = procinfo::process_path(window_pid(hwnd)).unwrap_or_default().to_lowercase();
            let app_id = if is_store_host(&exe) { hosted_app_id(hwnd, &hwnds) } else { None };
            AppWindow { hwnd, exe, app_id }
        })
        .collect()
}

/// On-screen rectangle of a window (without the invisible resize border).
pub fn window_rect(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe {
        if IsIconic(hwnd).as_bool() {
            return None;
        }
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .ok()?;
    }
    Some(r)
}

// ---- Pins -------------------------------------------------------------------

#[derive(Clone)]
pub struct Pin {
    pub path: String,
    pub name: String,
    pub exe: String,
    /// For Squirrel-installed apps (Discord, Slack …): the exe name the
    /// pinned `Update.exe --processStart <name>` starts, lower-case.
    pub squirrel_app: Option<String>,
    /// For Store-installed apps: the package family (name + publisher), which
    /// stays the same across updates while the versioned folder changes.
    pub family: Option<String>,
}

/// The package family of a Store app, from its install path
/// (`…\WindowsApps\Name_1.2.3.0_x64__publisher\…`) or its Apps-folder
/// address (`shell:AppsFolder\Name_publisher!App`), lower-case.
pub fn package_family(path: &str) -> Option<String> {
    let lower = path.to_lowercase();
    if let Some(id) = lower.strip_prefix("shell:appsfolder\\") {
        return id.split_once('!').map(|(family, _)| family.to_string());
    }
    let (_, rest) = lower.split_once("\\windowsapps\\")?;
    let folder = rest.split('\\').next()?;
    // Package names can't contain '_', so the name is the first part and the
    // publisher id the last.
    let parts: Vec<&str> = folder.split('_').collect();
    (parts.len() >= 5).then(|| format!("{}_{}", parts[0], parts[parts.len() - 1]))
}

/// The name the shell shows for a path or `shell:AppsFolder\…` address.
fn shell_display_name(path: &str) -> Option<String> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY};
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let s = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        s.filter(|s| !s.is_empty())
    }
}

fn pins_file() -> PathBuf {
    crate::storage::data_dir().join("dock_pins.txt")
}

/// Exe a shortcut points to, lower-case ("" for Store apps and other
/// shortcuts without a file target). The taskbar's File Explorer shortcut
/// has no file target, so it is recognised by its app ID (or name).
fn shortcut_target(lnk: &str) -> (String, String) {
    unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else {
            return (String::new(), String::new());
        };
        let Ok(file) = link.cast::<IPersistFile>() else { return (String::new(), String::new()) };
        if file.Load(&HSTRING::from(lnk), STGM_READ).is_err() {
            return (String::new(), String::new());
        }
        let mut buf = [0u16; 1024];
        let mut fd = WIN32_FIND_DATAW::default();
        let target = if link.GetPath(&mut buf, &mut fd, 0).is_ok() {
            super::wide_str(&buf).to_lowercase()
        } else {
            String::new()
        };
        if !target.is_empty() {
            let mut args = [0u16; 1024];
            let args = if link.GetArguments(&mut args).is_ok() {
                super::wide_str(&args)
            } else {
                String::new()
            };
            return (target, args);
        }
        let aumid = shortcut_app_id(&link);
        let stem = Path::new(lnk).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        if aumid.eq_ignore_ascii_case("Microsoft.Windows.Explorer") || stem == "file explorer" {
            return (explorer_exe(), String::new());
        }
        (String::new(), String::new())
    }
}

/// Squirrel installers (Discord, Slack …) pin `Update.exe --processStart
/// Discord.exe`; the app itself runs from a versioned subfolder. Returns
/// the app's exe name, lower-case.
fn squirrel_app(target: &str, args: &str) -> Option<String> {
    if !target.ends_with("\\update.exe") {
        return None;
    }
    let mut parts = args.split_whitespace();
    while let Some(a) = parts.next() {
        if a.eq_ignore_ascii_case("--processStart") {
            return parts.next().map(|n| n.trim_matches('"').to_lowercase()).filter(|n| !n.is_empty());
        }
    }
    None
}

/// For an exe that may belong to a Squirrel install (`<root>\Update.exe`,
/// the app in versioned `<root>\app-1.2.3\` folders, and a stub
/// `<root>\<App>.exe` that starts the newest version): the install root and
/// the app's exe name, both lower-case. Only the path's shape is checked.
fn squirrel_parts(exe: &str) -> Option<(String, String)> {
    let p = Path::new(exe);
    let name = p.file_name()?.to_string_lossy().to_lowercase();
    if name == "update.exe" {
        return None;
    }
    let dir = p.parent()?;
    let in_app_folder = dir.file_name().map(|f| f.to_string_lossy().to_lowercase().starts_with("app-")).unwrap_or(false);
    let root = if in_app_folder { dir.parent()? } else { dir };
    Some((root.to_string_lossy().to_lowercase(), name))
}

/// `squirrel_parts`, for an install that really is Squirrel's.
fn squirrel_install(exe: &str) -> Option<(String, String)> {
    squirrel_parts(exe).filter(|(root, _)| Path::new(root).join("update.exe").exists())
}

/// PKEY_AppUserModel_ID, built from an existing key of the same type.
macro_rules! app_id_key {
    () => {{
        let mut key = PKEY_Device_FriendlyName;
        key.fmtid = GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3);
        key.pid = 5;
        key
    }};
}

/// The AppUserModelID of a Store app's window (e.g.
/// `Microsoft.WindowsCalculator_8wekyb3d8bbwe!App`), used to find its icon.
/// Store apps run inside ApplicationFrameHost, whose frame window often
/// carries the ID; if not, the app's own process (behind the frame's
/// CoreWindow child) knows it.
pub fn window_app_id(hwnd: HWND) -> Option<String> {
    use windows::Win32::UI::Shell::PropertiesSystem::SHGetPropertyStoreForWindow;
    unsafe {
        let store: windows::core::Result<IPropertyStore> = SHGetPropertyStoreForWindow(hwnd);
        if let Ok(store) = store {
            if let Ok(v) = store.GetValue(&app_id_key!()) {
                let id = v.to_string();
                if !id.is_empty() {
                    return Some(id);
                }
            }
        }
    }
    core_window_app_id(hwnd)
}

fn core_window_app_id(frame: HWND) -> Option<String> {
    use windows::Win32::Foundation::{BOOL, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::EnumChildWindows;

    unsafe extern "system" fn find(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if class_name(hwnd) == "Windows.UI.Core.CoreWindow" {
            *(lparam.0 as *mut HWND) = hwnd;
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut core = HWND::default();
    unsafe {
        let _ = EnumChildWindows(frame, Some(find), LPARAM(&mut core as *mut HWND as isize));
    }
    if core.is_invalid() {
        return None;
    }
    process_app_id(window_pid(core))
}

/// The AppUserModelID of a packaged app's process (None for ordinary apps).
pub fn process_app_id(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let rc = GetApplicationUserModelId(process, &mut len, windows::core::PWSTR(buf.as_mut_ptr()));
        let _ = CloseHandle(process);
        if rc.0 != 0 {
            return None;
        }
        Some(super::wide_str(&buf)).filter(|s| !s.is_empty())
    }
}

/// A shortcut's AppUserModelID (the ID the taskbar groups windows by).
fn shortcut_app_id(link: &IShellLinkW) -> String {
    unsafe {
        let Ok(store) = link.cast::<IPropertyStore>() else { return String::new() };
        store.GetValue(&app_id_key!()).map(|v| v.to_string()).unwrap_or_default()
    }
}

fn explorer_exe() -> String {
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    format!("{windir}\\explorer.exe").to_lowercase()
}

/// Folders that hold many unrelated apps, so sharing one says nothing.
fn shared_folders() -> Vec<String> {
    let mut out = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "LOCALAPPDATA", "APPDATA", "USERPROFILE", "SystemDrive"] {
        if let Ok(v) = std::env::var(var) {
            let v = v.trim_end_matches('\\').to_lowercase();
            out.push(format!("{v}\\windowsapps"));
            out.push(format!("{v}\\programs"));
            out.push(v);
        }
    }
    out
}

/// The folder an app is installed in, if it's specific to that app (not
/// Windows itself, Program Files, AppData and the like).
fn app_folder(exe: &str, shared: &[String]) -> Option<String> {
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    app_folder_in(exe, shared, &windir)
}

fn app_folder_in(exe: &str, shared: &[String], windir: &str) -> Option<String> {
    let dir = Path::new(exe).parent()?.to_string_lossy().to_lowercase();
    let windir = windir.to_lowercase();
    if dir.is_empty() || dir == windir || dir.starts_with(&format!("{windir}\\")) || shared.contains(&dir) {
        return None;
    }
    Some(dir)
}

/// Is `exe` in a subfolder of `folder` (not in `folder` itself)? Apps that
/// keep several programs side by side in one folder (Office's Word and
/// Excel) are separate apps; a helper lives in its own subfolder.
fn in_subfolder(exe: &str, folder: &str) -> bool {
    Path::new(exe)
        .parent()
        .map(|d| d.to_string_lossy().to_lowercase().starts_with(&format!("{folder}\\")))
        .unwrap_or(false)
}

thread_local! {
    static COMPANIES: std::cell::RefCell<std::collections::HashMap<String, Option<String>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    static NAMES: std::cell::RefCell<std::collections::HashMap<String, String>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// `procinfo::app_name`, remembered per exe: it reads the exe's version info
/// from disk, and the dock asks for every running app each second.
fn cached_app_name(exe: &str) -> String {
    NAMES.with(|c| c.borrow_mut().entry(exe.to_string()).or_insert_with(|| procinfo::app_name(exe)).clone())
}

/// Do two exes come from the same publisher (version-info "Company")? Keeps
/// games installed inside Steam's folder from counting as part of Steam.
fn same_company(a: &str, b: &str) -> bool {
    let company = |exe: &str| {
        COMPANIES.with(|c| {
            c.borrow_mut()
                .entry(exe.to_string())
                .or_insert_with(|| procinfo::company_name(exe).map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()))
                .clone()
        })
    };
    match (company(a), company(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// Does a window's exe belong to a pin installed in `folder`?
fn window_matches_pin(window_exe: &str, pin: &Pin, folder: &str) -> bool {
    if !in_subfolder(window_exe, folder) {
        return false;
    }
    match &pin.squirrel_app {
        Some(app) => Path::new(window_exe).file_name().map(|f| f.to_string_lossy().to_lowercase()).as_ref() == Some(app),
        None => same_company(window_exe, &pin.exe),
    }
}

/// The exe that starts an app, given its windows. Apps like Steam draw
/// their windows from a helper (steamwebhelper.exe, several folders down)
/// that does nothing when launched on its own, so walk up each window's
/// parent processes while they belong to the same install and publisher,
/// and keep the result closest to the install's root.
pub fn launcher_for(windows: &[HWND]) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    // pid -> parent pid, from one snapshot of all processes.
    let mut parents = std::collections::HashMap::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                parents.insert(entry.th32ProcessID, entry.th32ParentProcessID);
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    let shared = shared_folders();
    windows
        .iter()
        .filter_map(|&hwnd| {
            let mut pid = window_pid(hwnd);
            let mut exe = procinfo::process_path(pid)?.to_lowercase();
            for _ in 0..8 {
                let Some(&parent) = parents.get(&pid) else { break };
                if parent == 0 || parent == pid {
                    break;
                }
                // If the parent exited and its id was reused, this finds an
                // unrelated exe, which the checks below reject.
                let Some(parent_exe) = procinfo::process_path(parent).map(|p| p.to_lowercase()) else { break };
                let Some(folder) = app_folder(&parent_exe, &shared) else { break };
                let same_dir = Path::new(&exe).parent().map(|d| d.to_string_lossy().to_lowercase()).as_ref() == Some(&folder);
                if !(same_dir || in_subfolder(&exe, &folder)) || !(parent_exe == exe || same_company(&parent_exe, &exe)) {
                    break;
                }
                exe = parent_exe;
                pid = parent;
            }
            Some(exe)
        })
        .min_by_key(|exe| exe.matches('\\').count())
}

/// A pin for an exe, a shortcut or a `shell:AppsFolder\…` address.
pub fn pin_from_path(path: &str) -> Pin {
    let lower = path.to_lowercase();
    if lower.starts_with("shell:appsfolder\\") {
        let name = shell_display_name(path)
            .unwrap_or_else(|| path.rsplit(['\\', '!']).next().unwrap_or(path).to_string());
        return Pin { path: path.to_string(), name, exe: String::new(), squirrel_app: None, family: package_family(path) };
    }
    let (name, exe) = if lower.ends_with(".lnk") {
        let name = Path::new(path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let (exe, args) = shortcut_target(path);
        let squirrel_app = squirrel_app(&exe, &args);
        let family = package_family(&exe);
        return Pin { path: path.to_string(), name, exe, squirrel_app, family };
    } else if let Some((root, app)) = squirrel_install(&lower) {
        // Pinned by its versioned exe (Discord's app-1.0.9268\Discord.exe),
        // which an update deletes: pin the install's stub, which starts the
        // newest version, and match windows like a shortcut to Update.exe.
        let stub = format!("{root}\\{app}");
        let path = if Path::new(&stub).exists() { stub } else { path.to_string() };
        let name = procinfo::app_name(&path);
        return Pin { path, name, exe: format!("{root}\\update.exe"), squirrel_app: Some(app), family: None };
    } else {
        (procinfo::app_name(path), lower)
    };
    let family = package_family(&exe);
    Pin { path: path.to_string(), name, exe, squirrel_app: None, family }
}

/// A pin for a Store app by its AppUserModelID, which survives app updates.
pub fn pin_for_app_id(id: &str) -> Pin {
    pin_from_path(&format!("shell:AppsFolder\\{id}"))
}

/// The user's taskbar pins, used to fill the dock the first time.
fn taskbar_pins() -> Vec<String> {
    let Some(appdata) = std::env::var_os("APPDATA") else { return Vec::new() };
    let dir = PathBuf::from(appdata).join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar");
    let mut out: Vec<String> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().map(|x| x.eq_ignore_ascii_case("lnk")).unwrap_or(false))
                .map(|p| p.to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|p| p.to_lowercase());
    out
}

pub fn load_pins() -> Vec<Pin> {
    let file = pins_file();
    // A lock (an antivirus scan at sign-in) usually lasts a moment: try twice.
    let read = fs::read_to_string(&file).or_else(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            return Err(e);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
        fs::read_to_string(&file)
    });
    let paths: Vec<String> = match read {
        Ok(text) => text
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let imported = taskbar_pins();
            save_pin_paths(&imported);
            imported
        }
        Err(e) => {
            // Locked or unreadable: don't replace the user's pins with the taskbar's.
            crate::log::write(&format!("could not read dock_pins.txt: {e}"));
            PINS_UNREADABLE.store(true, std::sync::atomic::Ordering::Relaxed);
            Vec::new()
        }
    };
    let pins: Vec<Pin> = paths.iter().map(|p| pin_from_path(p)).collect();
    // Keep the file in step when a pin was moved (a Squirrel app's versioned
    // exe to its stub).
    if pins.iter().zip(&paths).any(|(pin, path)| &pin.path != path) {
        save_pins(&pins);
    }
    for p in &pins {
        // File names only, so the log doesn't carry the user name or paths.
        let file = |p: &str| Path::new(p).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let (pin, exe) = (file(&p.path), file(&p.exe));
        // A pin to an exe that is that exe says nothing, nor does a Store
        // app's (no exe); log only shortcuts and lookups.
        if p.squirrel_app.is_none() && (pin.eq_ignore_ascii_case(&exe) || exe.is_empty()) {
            continue;
        }
        let starts = p.squirrel_app.as_ref().map(|a| format!(" (starts {a})")).unwrap_or_default();
        crate::log::write(&format!("dock pin {pin} -> {exe:?}{starts}"));
    }
    pins
}

/// Set when dock_pins.txt exists but couldn't be read: the dock then starts
/// with no pins, and saving that would wipe the user's list.
static PINS_UNREADABLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn save_pin_paths(paths: &[String]) {
    if PINS_UNREADABLE.load(std::sync::atomic::Ordering::Relaxed) {
        crate::log::write("not saving dock pins: dock_pins.txt couldn't be read at start");
        return;
    }
    let mut text = String::from("# Apps pinned to the betterUI dock, one shortcut or exe path per line.\n");
    for p in paths {
        text.push_str(p);
        text.push('\n');
    }
    if let Err(e) = crate::storage::save_file(&pins_file(), &text) {
        crate::log::write(&format!("could not save dock pins: {e}"));
    }
}

pub fn save_pins(pins: &[Pin]) {
    let paths: Vec<String> = pins.iter().map(|p| p.path.clone()).collect();
    save_pin_paths(&paths);
}

/// Combine pins and open windows into dock items: pins first (in pin
/// order), then running apps that aren't pinned (in first-seen order).
pub fn dock_items(pins: &[Pin], windows: &[AppWindow]) -> Vec<DockItem> {
    let mut items: Vec<DockItem> = pins
        .iter()
        .map(|p| DockItem {
            name: p.name.clone(),
            launch: Some(p.path.clone()),
            exe: p.exe.clone(),
            windows: Vec::new(),
            pinned: true,
        })
        .collect();
    let shared = shared_folders();
    let pin_folders: Vec<Option<String>> = pins.iter().map(|p| app_folder(&p.exe, &shared)).collect();
    for w in windows {
        // Store apps in the shared host exe are told apart by app id (below).
        let key_exe = if is_store_host(&w.exe) { String::new() } else { w.exe.clone() };
        if !key_exe.is_empty() {
            if let Some(item) = items.iter_mut().find(|i| i.exe == key_exe) {
                item.windows.push(w.hwnd);
                continue;
            }
            // A Store app: match by package, since an update moves it to a
            // new versioned folder.
            if let Some(family) = package_family(&key_exe) {
                if let Some(i) = pins.iter().position(|p| p.family.as_deref() == Some(family.as_str())) {
                    items[i].windows.push(w.hwnd);
                    continue;
                }
            }
            // A window from another exe of a pinned app's install, e.g.
            // Discord.exe under a pin to Discord's Update.exe launcher, or
            // steamwebhelper.exe under a pin to steam.exe. The most specific
            // (deepest) matching install folder wins.
            let best = pin_folders
                .iter()
                .enumerate()
                .filter_map(|(i, f)| f.as_ref().filter(|f| window_matches_pin(&key_exe, &pins[i], f)).map(|f| (i, f.len())))
                .max_by_key(|&(_, len)| len)
                .map(|(i, _)| i);
            if let Some(i) = best {
                items[i].windows.push(w.hwnd);
                continue;
            }
        }
        // A Store app in the shared host: its pin is found by package, and
        // its Apps-folder address launches (and pins) it.
        let store_app = w.app_id.as_ref().filter(|_| key_exe.is_empty()).map(|id| format!("shell:AppsFolder\\{id}"));
        if let Some(address) = &store_app {
            let family = package_family(address);
            if let Some(i) = pins.iter().position(|p| family.is_some() && p.family == family) {
                items[i].windows.push(w.hwnd);
                continue;
            }
            if let Some(item) = items.iter_mut().find(|i| !i.pinned && i.launch.as_ref() == Some(address)) {
                item.windows.push(w.hwnd);
                continue;
            }
        }
        let name = if key_exe.is_empty() {
            window_title(w.hwnd)
        } else {
            cached_app_name(&w.exe)
        };
        items.push(DockItem {
            name,
            launch: if key_exe.is_empty() { store_app } else { Some(w.exe.clone()) },
            exe: key_exe,
            windows: vec![w.hwnd],
            pinned: false,
        });
    }
    items
}

fn window_title(hwnd: HWND) -> String {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Is a fullscreen app (game, video) in front on the monitor `m`?
///
/// A maximized window with a title bar or resizable frame isn't: with the
/// Windows taskbar hidden it also covers the whole monitor (its invisible
/// borders even reach past it), and treating it as fullscreen kept the
/// auto-hidden bar and dock from showing over it.
pub fn fullscreen_on(m: &RECT) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowLongW, GetWindowRect, IsZoomed, GWL_STYLE, WS_CAPTION, WS_THICKFRAME,
    };
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return false;
        }
        if window_pid(fg) == GetCurrentProcessId() {
            return false;
        }
        if matches!(class_name(fg).as_str(), "Progman" | "WorkerW") {
            return false;
        }
        if IsZoomed(fg).as_bool() {
            let style = GetWindowLongW(fg, GWL_STYLE) as u32;
            if style & WS_CAPTION.0 == WS_CAPTION.0 || style & WS_THICKFRAME.0 != 0 {
                return false;
            }
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return false;
        }
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

/// Does any app window overlap `area`?
pub fn any_window_overlaps(area: &RECT) -> bool {
    app_hwnds().into_iter().filter_map(window_rect).any(|r| {
        r.left < area.right && area.left < r.right && r.top < area.bottom && area.top < r.bottom
    })
}

/// Is one of betterUI's flyouts (audio, Bluetooth, control center, tray)
/// in front? The bars and the dock themselves don't count: the bar becomes
/// the foreground window when its right-click menu opens, and that must not
/// keep it from hiding.
pub fn own_flyout_in_front() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    unsafe {
        let fg = GetForegroundWindow();
        window_pid(fg) == GetCurrentProcessId()
            && matches!(
                class_name(fg).as_str(),
                "betterUI.AudioFlyout" | "betterUI.Panel" | "betterUI.TrayFlyout"
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared() -> Vec<String> {
        ["c:\\program files", "c:\\program files (x86)", "c:\\users\\me\\appdata\\local", "c:\\users\\me"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn app_folder_skips_shared_and_windows_folders() {
        let sh = shared();
        assert_eq!(app_folder_in("c:\\windows\\explorer.exe", &sh, "C:\\Windows"), None);
        assert_eq!(app_folder_in("c:\\windows\\system32\\notepad.exe", &sh, "C:\\Windows"), None);
        assert_eq!(app_folder_in("c:\\program files\\tool.exe", &sh, "C:\\Windows"), None);
        assert_eq!(
            app_folder_in("c:\\program files (x86)\\steam\\steam.exe", &sh, "C:\\Windows").as_deref(),
            Some("c:\\program files (x86)\\steam")
        );
    }

    #[test]
    fn subfolder_only_not_same_folder() {
        let office = "c:\\program files\\microsoft office\\root\\office16";
        assert!(!in_subfolder("c:\\program files\\microsoft office\\root\\office16\\excel.exe", office));
        let steam = "c:\\program files (x86)\\steam";
        assert!(in_subfolder("c:\\program files (x86)\\steam\\bin\\cef\\cef.win64\\steamwebhelper.exe", steam));
        assert!(!in_subfolder("c:\\program files (x86)\\steamextra\\x.exe", steam));
    }

    #[test]
    fn squirrel_shortcuts() {
        let t = "c:\\users\\me\\appdata\\local\\discord\\update.exe";
        assert_eq!(squirrel_app(t, "--processStart Discord.exe").as_deref(), Some("discord.exe"));
        assert_eq!(squirrel_app(t, "--processStart \"Discord.exe\"").as_deref(), Some("discord.exe"));
        assert_eq!(squirrel_app(t, ""), None);
        assert_eq!(squirrel_app("c:\\apps\\code.exe", "--processStart Discord.exe"), None);
    }

    #[test]
    fn squirrel_versioned_exe_and_stub_share_a_root() {
        let root = "c:\\users\\me\\appdata\\local\\discord".to_string();
        let app = "discord.exe".to_string();
        let parts = |p: &str| squirrel_parts(p);
        assert_eq!(parts("C:\\Users\\Me\\AppData\\Local\\Discord\\app-1.0.9268\\Discord.exe"), Some((root.clone(), app.clone())));
        assert_eq!(parts("c:\\users\\me\\appdata\\local\\discord\\discord.exe"), Some((root, app)));
        assert_eq!(parts("c:\\users\\me\\appdata\\local\\discord\\update.exe"), None);
    }

    #[test]
    fn store_app_family_survives_updates() {
        let old = "c:\\program files\\windowsapps\\claude_4.23118.0.0_x64__pzs8sxrjxfjjc\\app\\claude.exe";
        let new = "C:\\Program Files\\WindowsApps\\Claude_4.23118.1.0_x64__pzs8sxrjxfjjc\\app\\claude.exe";
        assert_eq!(package_family(old).as_deref(), Some("claude_pzs8sxrjxfjjc"));
        assert_eq!(package_family(old), package_family(new));
        assert_eq!(package_family("shell:AppsFolder\\Claude_pzs8sxrjxfjjc!Claude"), package_family(new));
        assert_eq!(package_family("c:\\program files\\steam\\steam.exe"), None);
        assert_eq!(package_family("shell:AppsFolder\\no-bang"), None);
    }

    #[test]
    fn updated_store_app_window_lands_on_its_pin() {
        let pin = |path: &str, exe: &str| Pin {
            path: path.into(),
            name: String::new(),
            exe: exe.into(),
            squirrel_app: None,
            family: package_family(exe).or_else(|| package_family(path)),
        };
        let old = "c:\\program files\\windowsapps\\claude_4.23118.0.0_x64__pzs8sxrjxfjjc\\app\\claude.exe";
        let pins = [
            pin("c:\\apps\\tool.exe", "c:\\apps\\tool.exe"),
            pin(old, old),
            pin("shell:AppsFolder\\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", ""),
        ];
        let claude = HWND(7 as *mut _);
        let notepad = HWND(8 as *mut _);
        let windows = [
            AppWindow { hwnd: claude, exe: "c:\\program files\\windowsapps\\claude_4.23118.1.0_x64__pzs8sxrjxfjjc\\app\\claude.exe".into(), app_id: None },
            AppWindow { hwnd: notepad, exe: "c:\\program files\\windowsapps\\microsoft.windowsnotepad_11.2608.2.0_x64__8wekyb3d8bbwe\\notepad\\notepad.exe".into(), app_id: None },
        ];
        let items = dock_items(&pins, &windows);
        // Pins come first, in pin order (dock::upgrade_store_pins relies on it),
        // and the updated apps' windows land on them: no extra icons.
        assert_eq!(items.len(), 3);
        for (item, p) in items.iter().zip(&pins) {
            assert_eq!(item.launch.as_deref(), Some(p.path.as_str()));
        }
        assert_eq!(items[1].windows, vec![claude]);
        assert_eq!(items[2].windows, vec![notepad]);
    }

    #[test]
    fn hosted_store_apps_land_on_their_pin_or_group_by_app() {
        // Calculator and the Store draw their windows through
        // ApplicationFrameHost; only the app id tells them apart.
        let host = "c:\\windows\\system32\\applicationframehost.exe";
        let calc_id = "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App";
        let store_id = "Microsoft.WindowsStore_8wekyb3d8bbwe!App";
        let calc_pin = format!("shell:AppsFolder\\{calc_id}");
        let pins = [Pin { path: calc_pin.clone(), name: "Calculator".into(), exe: String::new(), squirrel_app: None, family: package_family(&calc_pin) }];
        let window = |h: usize, id: &str| AppWindow { hwnd: HWND(h as *mut _), exe: host.into(), app_id: Some(id.into()) };
        let windows = [window(1, calc_id), window(2, store_id), window(3, store_id)];
        let items = dock_items(&pins, &windows);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].windows, vec![HWND(std::ptr::dangling_mut())]);
        // Not pinned: one icon for both Store windows, launchable and so pinnable.
        assert!(!items[1].pinned);
        assert_eq!(items[1].launch.as_deref(), Some(format!("shell:AppsFolder\\{store_id}").as_str()));
        assert_eq!(items[1].windows, vec![HWND(2 as *mut _), HWND(3 as *mut _)]);
    }

    #[test]
    fn squirrel_pin_matches_only_its_app() {
        let pin = Pin {
            path: "Discord.lnk".into(),
            name: "Discord".into(),
            exe: "c:\\users\\me\\appdata\\local\\discord\\update.exe".into(),
            squirrel_app: Some("discord.exe".into()),
            family: None,
        };
        let folder = "c:\\users\\me\\appdata\\local\\discord";
        assert!(window_matches_pin("c:\\users\\me\\appdata\\local\\discord\\app-1.0.9\\discord.exe", &pin, folder));
        assert!(!window_matches_pin("c:\\users\\me\\appdata\\local\\discord\\app-1.0.9\\other.exe", &pin, folder));
    }
}
