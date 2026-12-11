use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{CloseHandle, FreeLibrary, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, s, w};

use crate::error::{Result, RipError};
use crate::win32::registry::to_wide_null;

/// Returns `true` if the current process is running with an elevated (Administrator) token.
pub fn is_process_elevated() -> bool {
    let mut token = HANDLE::default();
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    if ok.is_err() {
        return false;
    }
    let mut elevation = TOKEN_ELEVATION::default();
    let mut ret_len: u32 = 0;
    let res = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
    };
    unsafe {
        let _ = CloseHandle(token);
    }
    res.is_ok() && elevation.TokenIsElevated != 0
}

/// Open the native Windows Device Manager Hardware Properties dialog for `instance_id`.
/// Spawns on a background thread because `DeviceProperties_RunDLLW` blocks until closed.
pub fn show_device_properties(instance_id: &str) -> Result<()> {
    let instance_id = instance_id.to_string();
    std::thread::Builder::new()
        .name("rip-devmgr-props".into())
        .spawn(move || {
            if let Err(err) = show_device_properties_blocking(&instance_id) {
                tracing::error!("Failed to open device properties: {err}");
            }
        })?;
    Ok(())
}

fn show_device_properties_blocking(instance_id: &str) -> Result<()> {
    type DevicePropertiesRunDllW = unsafe extern "system" fn(
        hwnd_stub: HWND,
        hinst: *mut c_void,
        cmd_line: PCWSTR,
        cmd_show: i32,
    ) -> i32;

    let module = unsafe { LoadLibraryW(w!("devmgr.dll")) }.map_err(|e| RipError::Win32 {
        api: "LoadLibraryW(devmgr.dll)",
        message: e.to_string(),
    })?;

    let proc = unsafe { GetProcAddress(module, s!("DeviceProperties_RunDLLW")) };
    let Some(proc) = proc else {
        unsafe {
            let _ = FreeLibrary(module);
        }
        return Err(RipError::Win32 {
            api: "GetProcAddress(DeviceProperties_RunDLLW)",
            message: "Procedure not found in devmgr.dll".into(),
        });
    };

    let func: DevicePropertiesRunDllW = unsafe { std::mem::transmute(proc) };
    let cmd_line = to_wide_null(&format!("/DeviceID {instance_id}"));
    unsafe {
        func(
            HWND::default(),
            std::ptr::null_mut(),
            PCWSTR(cmd_line.as_ptr()),
            SW_SHOWNORMAL.0,
        );
        let _ = FreeLibrary(module);
    }
    Ok(())
}

/// Open an external documentation URL in the default browser via `ShellExecuteW`.
pub fn open_url(url: &str) -> Result<()> {
    let wide_url = to_wide_null(url);
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide_url.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
    Ok(())
}

/// Relaunch the current executable with UAC Administrator elevation (`runas`).
pub fn relaunch_elevated() -> Result<()> {
    let exe = std::env::current_exe()?;
    let wide_exe = to_wide_null(&exe.to_string_lossy());
    let ret = unsafe {
        ShellExecuteW(
            None,
            w!("runas"),
            PCWSTR(wide_exe.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (ret.0 as isize) <= 32 {
        return Err(RipError::Win32 {
            api: "ShellExecuteW(runas)",
            message: format!("UAC elevation declined or failed (code {})", ret.0 as isize),
        });
    }
    Ok(())
}
