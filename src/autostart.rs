// "Start with Windows": a per-user Task Scheduler task that runs betterUI the
// moment you sign in. Windows holds back apps in the Run registry key for
// several seconds after sign-in, so with the Run key the Windows taskbar
// showed first and tray apps that started meanwhile registered their icons
// with Explorer instead of betterUI. A task for your own account needs no
// admin rights. If it can't be created, the Run key is used instead.

use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicU8, Ordering};

use windows::core::{w, PCWSTR};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE: PCWSTR = w!("betterUI");
const TASK: &str = "betterUI";

/// The command line Windows runs at sign-in, if betterUI is registered.
fn run_key_command() -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    if rc.is_err() {
        return None;
    }
    Some(crate::system::wide_str(&buf))
}

fn current_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\"", exe.display()))
}

/// Whether start-with-Windows is on, as last looked up (0 = not yet, 1 = off,
/// 2 = on), so the bar's right-click menu opens without asking Windows.
static ENABLED: AtomicU8 = AtomicU8::new(0);

fn remember(on: bool) {
    ENABLED.store(if on { 2 } else { 1 }, Ordering::Relaxed);
}

/// Will Windows start betterUI at sign-in?
fn registered() -> bool {
    task_command().is_some() || run_key_command().is_some()
}

pub fn is_enabled() -> bool {
    match ENABLED.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let on = registered();
            remember(on);
            on
        }
    }
}

pub fn set_enabled(on: bool) {
    set_enabled_inner(on);
    // What Windows now says, not what was asked for: the change can fail.
    let now = registered();
    if now != on {
        crate::log::write(&format!("start with Windows could not be turned {}", if on { "on" } else { "off" }));
    }
    remember(now);
}

fn set_enabled_inner(on: bool) {
    if on {
        let Some(cmd) = current_command() else { return };
        if create_task(&cmd) {
            remove_run_key();
        } else {
            crate::log::write("could not create the sign-in task; using the Run key instead");
            set_run_key(&cmd);
        }
    } else {
        if task_command().is_some() {
            let _ = schtasks(&["/Delete", "/TN", TASK, "/F"]);
        }
        remove_run_key();
    }
}

/// If start-with-Windows is on but points at a different copy of the exe,
/// point it at this one when this one is clearly the one to use (see
/// `should_move`). A setting from an older betterUI (Run key) moves to the
/// task.
pub fn refresh_path() {
    let Some(current) = current_command() else { return };
    let current_exe = current.trim_matches('"').to_lowercase();
    if let Some(task) = task_command() {
        remember(true);
        if task.to_lowercase() != current_exe && should_move(&task, &current_exe) {
            crate::log::write("start with Windows now points to this copy of betterUI");
            set_enabled(true);
        }
    } else if run_key_command().is_some() {
        crate::log::write("start with Windows: moving from the Run key to a sign-in task");
        set_enabled(true);
    } else {
        remember(false);
    }
}

/// Move the sign-in task from the copy at `task_exe` to this one only when
/// the task's copy is gone, this copy is a newer version, or the task runs a
/// development build and this copy isn't one. Otherwise just running another
/// copy (a test build, an older download) would take the setting over.
fn should_move(task_exe: &str, current_exe: &str) -> bool {
    if !std::path::Path::new(task_exe).exists() {
        return true;
    }
    if is_dev_build(task_exe) && !is_dev_build(current_exe) {
        return true;
    }
    match crate::system::procinfo::product_version(task_exe) {
        Some(theirs) => crate::system::procinfo::version_newer(env!("CARGO_PKG_VERSION"), &theirs),
        None => false,
    }
}

/// A build in cargo's output folder (`target\release`, `target\debug`).
fn is_dev_build(exe: &str) -> bool {
    let exe = exe.to_lowercase();
    exe.contains("\\target\\release\\") || exe.contains("\\target\\debug\\")
}

fn schtasks(args: &[&str]) -> Option<String> {
    // By full path: a bare name is looked for in betterUI's own folder first,
    // so another "schtasks.exe" in Downloads would run instead.
    let exe = format!("{}\\System32\\schtasks.exe", crate::system::windows_dir());
    let out = Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW.0).output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        crate::log::write(&format!(
            "schtasks {}: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
        None
    }
}

/// The exe the sign-in task runs, if the task exists. Read through the Task
/// Scheduler itself: schtasks.exe prints in the console's code page, where a
/// path with letters like "Ø" comes back as "O".
fn task_command() -> Option<String> {
    use windows::core::{Interface, BSTR, VARIANT};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::TaskScheduler::{IExecAction, ITaskService, TaskScheduler};
    unsafe {
        // Already done on the UI thread; `--start-with-windows` comes here first.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).ok()?;
        service.Connect(&VARIANT::default(), &VARIANT::default(), &VARIANT::default(), &VARIANT::default()).ok()?;
        let task = service.GetFolder(&BSTR::from("\\")).ok()?.GetTask(&BSTR::from(TASK)).ok()?;
        let action: IExecAction = task.Definition().ok()?.Actions().ok()?.get_Item(1).ok()?.cast().ok()?;
        let mut path = BSTR::new();
        action.Path(&mut path).ok()?;
        Some(path.to_string().trim().trim_matches('"').to_string())
    }
}

fn create_task(cmd: &str) -> bool {
    let exe = cmd.trim_matches('"');
    let user = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
        (Ok(d), Ok(u)) => format!("{d}\\{u}"),
        (_, Ok(u)) => u,
        _ => return false,
    };
    let xml = task_xml(&xml_escape(&user), &xml_escape(exe));
    let path = std::env::temp_dir().join("betterui-task.xml");
    // schtasks reads UTF-16 task files reliably: little-endian with a BOM.
    let mut bytes = vec![0xFF, 0xFE];
    for u in xml.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    if std::fs::write(&path, bytes).is_err() {
        return false;
    }
    let ok = schtasks(&["/Create", "/TN", TASK, "/XML", &path.to_string_lossy(), "/F"]).is_some();
    let _ = std::fs::remove_file(&path);
    ok
}

/// Runs at sign-in of this user only, without admin rights, at normal
/// priority (tasks default to below normal), with no time limit (tasks
/// default to being stopped after 3 days), on battery too.
fn task_xml(user: &str, exe: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Starts betterUI when you sign in. Turn it off from betterUI: right-click the bar, Start with Windows.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{exe}"</Command>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn set_run_key(cmd: &str) {
    let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
    let rc = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE,
            REG_SZ.0,
            Some(wide.as_ptr() as *const _),
            (wide.len() * 2) as u32,
        )
    };
    if rc.is_err() {
        crate::log::write(&format!("could not enable start with Windows: {rc:?}"));
    }
}

fn remove_run_key() {
    if run_key_command().is_some() {
        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_xml_escapes_the_exe_path() {
        let exe = r"C:\Users\A & B\Downloads\betterui.exe";
        let xml = task_xml("PC\\a", &xml_escape(exe));
        assert!(xml.contains(r#"<Command>"C:\Users\A &amp; B\Downloads\betterui.exe"</Command>"#));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
    }

    #[test]
    fn dev_builds_are_recognised() {
        assert!(is_dev_build(r"C:\Users\a\Documents\betterUI\target\release\betterui.exe"));
        assert!(is_dev_build(r"c:\code\betterui\TARGET\Debug\betterui.exe"));
        assert!(!is_dev_build(r"C:\Users\a\Downloads\betterui.exe"));
    }
}
