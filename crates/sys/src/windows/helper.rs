//! Optional "Baton Helper" for Windows (needs administrator rights once).
//!
//! Windows does not let normal programs type on the sign-in screen, in UAC
//! prompts or into apps running as administrator. The helper is a small
//! LocalSystem service that keeps an injector process running in the active
//! console session. Baton sends the input it receives from the other computer
//! to that injector through a local named pipe; the injector follows the
//! input desktop (Default or Winlogon) and calls SendInput there.
//!
//! Without the helper Baton injects directly (everything but the secure
//! desktop and elevated windows works).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use baton_core::protocol::{self, Input, MAX_INPUT_FRAME};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, GENERIC_ALL, GENERIC_WRITE, GetLastError, HANDLE, HLOCAL,
    INVALID_HANDLE_VALUE, LocalFree, STILL_ACTIVE,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    DuplicateTokenEx, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, SecurityImpersonation,
    SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY,
    TOKEN_DUPLICATE, TOKEN_QUERY, TokenPrimary, TokenSessionId,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, OPEN_EXISTING, PIPE_ACCESS_INBOUND, ReadFile, WriteFile,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_sys::Win32::System::RemoteDesktop::WTSGetActiveConsoleSessionId;
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, HDESK, OpenInputDesktop, SetThreadDesktop,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessAsUserW, GetCurrentProcess, GetExitCodeProcess,
    OpenProcessToken, PROCESS_INFORMATION, STARTUPINFOW, TerminateProcess,
};

use super::wide;
use crate::platform::Injector;

pub const SERVICE_NAME: &str = "BatonHelper";
const PIPE_NAME: &str = r"\\.\pipe\baton-inject";
/// SYSTEM full access, interactive users may write.
const PIPE_SDDL: &str = "D:(A;;GA;;;SY)(A;;GRGW;;;IU)";
const HELPER_EXE: &str = "baton-helper.exe";
const FIREWALL_RULE: &str = "Baton";

// ---------------------------------------------------------------------------
// Client used by the normal (per-user) app
// ---------------------------------------------------------------------------

pub struct HelperClient {
    pipe: HANDLE,
    next_try: Instant,
}

// SAFETY: the pipe handle is only used through &mut self.
unsafe impl Send for HelperClient {}

impl Default for HelperClient {
    fn default() -> Self {
        Self {
            pipe: null_mut(),
            next_try: Instant::now(),
        }
    }
}

impl HelperClient {
    fn connect(&mut self) {
        let name = wide(PIPE_NAME);
        // SAFETY: opening a named pipe for writing; failure returns INVALID_HANDLE_VALUE.
        let h = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_WRITE,
                0,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            )
        };
        self.pipe = if h == INVALID_HANDLE_VALUE {
            null_mut()
        } else {
            h
        };
    }

    fn close(&mut self) {
        if !self.pipe.is_null() {
            // SAFETY: handle opened by `connect`, closed once.
            unsafe { CloseHandle(self.pipe) };
            self.pipe = null_mut();
        }
    }

    /// Hand `input` to the helper. `false` means "inject it yourself".
    pub fn send(&mut self, input: &Input) -> bool {
        if self.pipe.is_null() {
            if Instant::now() < self.next_try {
                return false;
            }
            self.connect();
            if self.pipe.is_null() {
                self.next_try = Instant::now() + Duration::from_secs(3);
                return false;
            }
        }
        let frame = protocol::frame(input);
        let mut written = 0u32;
        // SAFETY: writing a local buffer to our pipe handle.
        let ok = unsafe {
            WriteFile(
                self.pipe,
                frame.as_ptr(),
                frame.len() as u32,
                &mut written,
                null_mut(),
            )
        } != 0;
        if !ok || written as usize != frame.len() {
            self.close();
            self.next_try = Instant::now() + Duration::from_secs(1);
            return false;
        }
        true
    }
}

impl Drop for HelperClient {
    fn drop(&mut self) {
        self.close();
    }
}

// ---------------------------------------------------------------------------
// Injector process (runs as SYSTEM inside the user's session)
// ---------------------------------------------------------------------------

struct DesktopFollower(HDESK);

impl DesktopFollower {
    /// Attach this thread to whichever desktop receives input right now.
    fn follow(&mut self) {
        // SAFETY: desktop handles are opened and closed in pairs.
        unsafe {
            let d = OpenInputDesktop(0, 0, GENERIC_ALL);
            if d.is_null() {
                return;
            }
            if SetThreadDesktop(d) != 0 {
                if !self.0.is_null() {
                    CloseDesktop(self.0);
                }
                self.0 = d;
            } else {
                CloseDesktop(d);
            }
        }
    }
}

fn read_exact(pipe: HANDLE, buf: &mut [u8]) -> bool {
    let mut off = 0;
    while off < buf.len() {
        let mut n = 0u32;
        // SAFETY: reading into the unfilled tail of `buf`.
        let ok = unsafe {
            ReadFile(
                pipe,
                buf[off..].as_mut_ptr(),
                (buf.len() - off) as u32,
                &mut n,
                null_mut(),
            )
        } != 0;
        if !ok || n == 0 {
            return false;
        }
        off += n as usize;
    }
    true
}

fn create_pipe() -> HANDLE {
    let sddl = wide(PIPE_SDDL);
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: SDDL string is NUL-terminated; the descriptor is freed below.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        ) == 0
        {
            return INVALID_HANDLE_VALUE;
        }
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let name = wide(PIPE_NAME);
        let h = CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_INBOUND,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            64 * 1024,
            0,
            &sa,
        );
        LocalFree(sd as HLOCAL);
        h
    }
}

/// Entry point of `baton --helper-injector`. Never returns normally.
pub fn run_injector() -> ! {
    let mut desk = DesktopFollower(null_mut());
    loop {
        let pipe = create_pipe();
        if pipe == INVALID_HANDLE_VALUE {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }
        // SAFETY: waits for one client on our pipe instance.
        let connected = unsafe { ConnectNamedPipe(pipe, null_mut()) } != 0
            || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
        if connected {
            if let Ok(mut inj) = Injector::new() {
                let mut len = [0u8; 4];
                while read_exact(pipe, &mut len) {
                    let n = u32::from_le_bytes(len) as usize;
                    if n > MAX_INPUT_FRAME {
                        break;
                    }
                    let mut body = vec![0u8; n];
                    if !read_exact(pipe, &mut body) {
                        break;
                    }
                    let Ok(input) = protocol::decode::<Input>(&body) else {
                        continue;
                    };
                    desk.follow();
                    apply(&mut inj, input);
                }
                desk.follow();
                inj.release_all();
            }
        }
        // SAFETY: closing our pipe instance.
        unsafe {
            DisconnectNamedPipe(pipe);
            CloseHandle(pipe);
        }
    }
}

fn apply(inj: &mut Injector, input: Input) {
    match input {
        Input::Key { key, down } => inj.key(key, down),
        Input::Button { button, down } => inj.button(button, down),
        Input::Move { dx, dy } => inj.move_rel(dx as f64, dy as f64),
        Input::Wheel { dx, dy } => inj.wheel(dx as f64, dy as f64),
        Input::ReleaseAll => inj.release_all(),
        Input::KeepAlive => {}
    }
}

// ---------------------------------------------------------------------------
// Service (LocalSystem) that keeps the injector running in the console session
// ---------------------------------------------------------------------------

fn spawn_injector(session: u32) -> Option<HANDLE> {
    let exe = std::env::current_exe().ok()?;
    let mut cmd = wide(&format!("\"{}\" --helper-injector", exe.display()));
    let mut desktop = wide("winsta0\\default");
    // SAFETY: token and process handles are closed by the caller / below.
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_DUPLICATE
                | TOKEN_ADJUST_SESSIONID
                | TOKEN_QUERY
                | TOKEN_ASSIGN_PRIMARY
                | TOKEN_ADJUST_DEFAULT,
            &mut token,
        ) == 0
        {
            return None;
        }
        let mut primary: HANDLE = null_mut();
        let dup = DuplicateTokenEx(
            token,
            0x0200_0000,
            null(),
            SecurityImpersonation,
            TokenPrimary,
            &mut primary,
        );
        CloseHandle(token);
        if dup == 0 {
            return None;
        }
        let sid = session;
        if SetTokenInformation(primary, TokenSessionId, (&sid as *const u32).cast(), 4) == 0 {
            CloseHandle(primary);
            return None;
        }
        let si = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: desktop.as_mut_ptr(),
            ..Default::default()
        };
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let ok = CreateProcessAsUserW(
            primary,
            null(),
            cmd.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_NO_WINDOW,
            null(),
            null(),
            &si,
            &mut pi,
        );
        CloseHandle(primary);
        if ok == 0 {
            return None;
        }
        CloseHandle(pi.hThread);
        Some(pi.hProcess)
    }
}

fn alive(process: HANDLE) -> bool {
    let mut code = 0u32;
    // SAFETY: querying a process handle we own.
    unsafe { GetExitCodeProcess(process, &mut code) != 0 && code == STILL_ACTIVE as u32 }
}

fn kill(process: HANDLE) {
    // SAFETY: terminating and closing a process handle we own.
    unsafe {
        TerminateProcess(process, 0);
        CloseHandle(process);
    }
}

windows_service::define_windows_service!(ffi_service_main, service_main);

/// Entry point of `baton --helper-service` (started by the service manager).
pub fn run_service() -> Result<(), String> {
    windows_service::service_dispatcher::start(SERVICE_NAME, ffi_service_main)
        .map_err(|e| e.to_string())
}

fn service_main(_args: Vec<OsString>) {
    use windows_service::service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    };
    use windows_service::service_control_handler::{self, ServiceControlHandlerResult};

    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    let handler = move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            let _ = stop_tx.send(());
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate | ServiceControl::SessionChange(_) => {
            ServiceControlHandlerResult::NoError
        }
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let Ok(status) = service_control_handler::register(SERVICE_NAME, handler) else {
        return;
    };
    let running = ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Running,
        controls_accepted: ServiceControlAccept::STOP
            | ServiceControlAccept::SHUTDOWN
            | ServiceControlAccept::SESSION_CHANGE,
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    };
    let _ = status.set_service_status(running.clone());

    let mut child: Option<(u32, HANDLE)> = None;
    loop {
        if stop_rx.recv_timeout(Duration::from_secs(2)).is_ok() {
            break;
        }
        // SAFETY: plain query.
        let session = unsafe { WTSGetActiveConsoleSessionId() };
        if session == u32::MAX {
            continue;
        }
        let healthy = child
            .as_ref()
            .is_some_and(|(s, p)| *s == session && alive(*p));
        if !healthy {
            if let Some((_, p)) = child.take() {
                kill(p);
            }
            child = spawn_injector(session).map(|p| (session, p));
        }
    }
    if let Some((_, p)) = child.take() {
        kill(p);
    }
    let _ = status.set_service_status(ServiceStatus {
        current_state: ServiceState::Stopped,
        controls_accepted: ServiceControlAccept::empty(),
        ..running
    });
}

// ---------------------------------------------------------------------------
// Install / uninstall / status (install and uninstall need elevation)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HelperStatus {
    pub installed: bool,
    pub running: bool,
}

pub fn status() -> HelperStatus {
    use windows_service::service::{ServiceAccess, ServiceState};
    use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
    let Ok(m) = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT) else {
        return HelperStatus::default();
    };
    match m.open_service(SERVICE_NAME, ServiceAccess::QUERY_STATUS) {
        Ok(s) => HelperStatus {
            installed: true,
            running: s
                .query_status()
                .map(|st| st.current_state == ServiceState::Running)
                .unwrap_or(false),
        },
        Err(_) => HelperStatus::default(),
    }
}

fn helper_dir() -> PathBuf {
    let pf = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    pf.join("Baton")
}

fn netsh(args: &[&str]) {
    let _ = std::process::Command::new("netsh").args(args).output();
}

/// Install (or update) the helper service and the firewall rule for `app_exe`.
pub fn install(app_exe: &Path) -> Result<(), String> {
    use windows_service::service::{
        ServiceAccess, ServiceErrorControl, ServiceInfo, ServiceStartType, ServiceType,
    };
    use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

    let _ = uninstall_service_only();
    let dir = helper_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let target = dir.join(HELPER_EXE);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    std::fs::copy(&me, &target).map_err(|e| format!("cannot copy the helper: {e}"))?;

    let m = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )
    .map_err(|e| format!("service manager: {e}"))?;
    let info = ServiceInfo {
        name: SERVICE_NAME.into(),
        display_name: "Baton Helper".into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: target,
        launch_arguments: vec!["--helper-service".into()],
        dependencies: vec![],
        account_name: None,
        account_password: None,
    };
    let svc = m
        .create_service(
            &info,
            ServiceAccess::CHANGE_CONFIG | ServiceAccess::START | ServiceAccess::QUERY_STATUS,
        )
        .map_err(|e| format!("cannot create the service: {e}"))?;
    let _ = svc.set_description(
        "Lets Baton type on the Windows sign-in screen, in UAC prompts and in administrator apps.",
    );
    svc.start::<&str>(&[])
        .map_err(|e| format!("cannot start the service: {e}"))?;

    netsh(&[
        "advfirewall",
        "firewall",
        "delete",
        "rule",
        &format!("name={FIREWALL_RULE}"),
    ]);
    netsh(&[
        "advfirewall",
        "firewall",
        "add",
        "rule",
        &format!("name={FIREWALL_RULE}"),
        "dir=in",
        "action=allow",
        &format!("program={}", app_exe.display()),
        "enable=yes",
        "profile=any",
    ]);
    Ok(())
}

fn uninstall_service_only() -> Result<(), String> {
    use windows_service::service::{ServiceAccess, ServiceState};
    use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
    let m = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .map_err(|e| e.to_string())?;
    let svc = m
        .open_service(
            SERVICE_NAME,
            ServiceAccess::STOP | ServiceAccess::DELETE | ServiceAccess::QUERY_STATUS,
        )
        .map_err(|e| e.to_string())?;
    let _ = svc.stop();
    for _ in 0..20 {
        if svc
            .query_status()
            .map(|s| s.current_state == ServiceState::Stopped)
            .unwrap_or(true)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    svc.delete().map_err(|e| e.to_string())
}

pub fn uninstall() -> Result<(), String> {
    let r = uninstall_service_only();
    std::thread::sleep(Duration::from_millis(500));
    let _ = std::fs::remove_file(helper_dir().join(HELPER_EXE));
    let _ = std::fs::remove_dir(helper_dir());
    netsh(&[
        "advfirewall",
        "firewall",
        "delete",
        "rule",
        &format!("name={FIREWALL_RULE}"),
    ]);
    r
}
