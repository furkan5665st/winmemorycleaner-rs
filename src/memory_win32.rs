use std::collections::BTreeSet;
use std::ffi::c_void;
use std::io::Write;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_CALL_NOT_IMPLEMENTED,
    ERROR_INVALID_PARAMETER, ERROR_NOT_ALL_ASSIGNED, ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SUCCESS,
    GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LUID, SYSTEMTIME,
};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, GetTokenInformation, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW,
    SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_NO_BUFFERING, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FlushFileBuffers, GetDriveTypeW, GetLogicalDrives, OPEN_EXISTING, SYNCHRONIZE,
};
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS, FormatMessageW,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::EventLog::{
    DeregisterEventSource, EVENTLOG_ERROR_TYPE, EVENTLOG_INFORMATION_TYPE, EVENTLOG_WARNING_TYPE,
    RegisterEventSourceW, ReportEventW,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Memory::SetSystemFileCacheSize;
use windows_sys::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, CloseServiceHandle, ControlService, CreateServiceW, DeleteService,
    OpenSCManagerW, OpenServiceW, QueryServiceStatus, RegisterServiceCtrlHandlerExW, SC_HANDLE,
    SC_MANAGER_CONNECT, SC_MANAGER_CREATE_SERVICE, SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP,
    SERVICE_AUTO_START, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, SERVICE_CONFIG_DESCRIPTION,
    SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP,
    SERVICE_DELAYED_AUTO_START_INFO, SERVICE_DESCRIPTIONW, SERVICE_ERROR_NORMAL,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_STATUS,
    SERVICE_STATUS_HANDLE, SERVICE_STOP, SERVICE_STOP_PENDING, SERVICE_STOPPED,
    SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS, SetServiceStatus, StartServiceCtrlDispatcherW,
    StartServiceW,
};
use windows_sys::Win32::System::SystemInformation::{
    GetLocalTime, GlobalMemoryStatusEx, IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_ARM64,
    MEMORYSTATUSEX, OSVERSIONINFOW,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateMutexW, GetCurrentProcess, GetCurrentProcessId, GetCurrentThread,
    HIGH_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, IsWow64Process2, NORMAL_PRIORITY_CLASS, OpenProcess,
    OpenProcessToken, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
    SetPriorityClass, SetProcessPriorityBoost, SetThreadPriority, SetThreadPriorityBoost,
    THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_LOWEST, THREAD_PRIORITY_NORMAL, TerminateProcess,
    WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_Programs, SHGetKnownFolderPath, ShellLink};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, FindWindowW, GetWindowTextW, GetWindowThreadProcessId,
    IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindowAsync,
};
use windows_sys::core::{BOOL, GUID, HRESULT, PCWSTR, PWSTR};

use crate::types::{
    AreaResult, Constants, LogLevel, MemoryArea, MemoryInfo, MemoryStats, OptimizationReason,
    OptimizationResult, OsVersion, Priority,
};

const DRIVE_FIXED: u32 = 3;
const DELETE_ACCESS: u32 = 0x0001_0000;
const SERVICE_ALL_ACCESS_MASK: u32 = 0x000F_01FF;
const S_OK: HRESULT = 0;
const S_FALSE: HRESULT = 1;
const RPC_E_CHANGED_MODE: HRESULT = -2147417850_i32; // 0x80010106

const IID_ISHELL_LINK_W: GUID = GUID::from_u128(0x000214F9_0000_0000_C000_000000000046);
const IID_IPERSIST_FILE: GUID = GUID::from_u128(0x0000010B_0000_0000_C000_000000000046);

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSetSystemInformation(
        system_information_class: i32,
        system_information: *const c_void,
        system_information_length: u32,
    ) -> i32;
    fn RtlGetVersion(lp_version_information: *mut OSVERSIONINFOW) -> i32;
    fn RtlNtStatusToDosError(status: i32) -> u32;
}

static CONSOLE_ENABLED: AtomicBool = AtomicBool::new(false);

struct OwnedHandle(HANDLE);

impl OwnedHandle {
    fn new(handle: HANDLE) -> Option<Self> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self(handle))
        }
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

struct OwnedScHandle(SC_HANDLE);

impl OwnedScHandle {
    fn new(handle: SC_HANDLE) -> Option<Self> {
        if handle.is_null() {
            None
        } else {
            Some(Self(handle))
        }
    }
}

impl Drop for OwnedScHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseServiceHandle(self.0);
            }
        }
    }
}

/// Keeps the process-wide single-instance kernel mutex alive until dropped.
pub struct SingleInstanceGuard(HANDLE);

// Mutex created with bInitialOwner = FALSE is not thread-affine; CloseHandle is safe from any thread.
unsafe impl Send for SingleInstanceGuard {}
unsafe impl Sync for SingleInstanceGuard {}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct MemoryCombineInformationEx {
    handle: usize,
    pages_combined: usize,
    flags: u64,
}

#[repr(C)]
#[derive(Default)]
struct SystemFileCacheInformation32 {
    current_size: i32,
    peak_size: i32,
    page_fault_count: i32,
    minimum_working_set: i32,
    maximum_working_set: i32,
    current_size_including_transition_in_pages: i32,
    peak_size_including_transition_in_pages: i32,
    transition_repurpose_count: i32,
    flags: i32,
}

#[repr(C)]
#[derive(Default)]
struct SystemFileCacheInformation64 {
    current_size: i64,
    peak_size: i64,
    page_fault_count: i64,
    minimum_working_set: i64,
    maximum_working_set: i64,
    current_size_including_transition_in_pages: i64,
    peak_size_including_transition_in_pages: i64,
    transition_repurpose_count: i64,
    flags: i64,
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn path_to_wide(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn from_wide_nul(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn win32_error_message(code: u32) -> String {
    let mut buf = [0u16; 512];
    let len = unsafe {
        FormatMessageW(
            FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
            ptr::null(),
            code,
            0,
            buf.as_mut_ptr(),
            buf.len() as u32,
            ptr::null(),
        )
    };
    if len > 0 {
        let msg = String::from_utf16_lossy(&buf[..len as usize])
            .trim()
            .to_string();
        if !msg.is_empty() {
            return format!("{msg} ({code})");
        }
    }
    format!("Win32 error {code}")
}

fn last_win32_error() -> String {
    win32_error_message(unsafe { GetLastError() })
}

fn ntstatus_error(status: i32) -> String {
    let dos = unsafe { RtlNtStatusToDosError(status) };
    format!(
        "{} [NTSTATUS 0x{:08X}]",
        win32_error_message(dos),
        status as u32
    )
}

/// Normalizes an executable/process name to lowercase without `.exe` suffix.
pub(crate) fn normalize_process_name(name: &str) -> String {
    let trimmed = name
        .trim_matches(|c: char| c == '\0' || c.is_whitespace())
        .to_lowercase();
    trimmed
        .strip_suffix(".exe")
        .unwrap_or(&trimmed)
        .trim()
        .to_string()
}

fn exclusion_match_key(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| *c != '\0' && !c.is_whitespace())
        .collect();
    let lower = clean.to_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_string()
}

fn is_process_excluded(exe_name: &str, exclusions: &BTreeSet<String>) -> bool {
    let key = exclusion_match_key(exe_name);
    exclusions
        .iter()
        .any(|entry| exclusion_match_key(entry) == key)
}

pub(crate) fn drive_letters_from_mask(mask: u32) -> Vec<char> {
    (0..26u8)
        .filter(|i| (mask & (1 << i)) != 0)
        .map(|i| (b'A' + i) as char)
        .collect()
}

pub(crate) fn format_drive_root(letter: char) -> String {
    format!("{}:\\", letter.to_ascii_uppercase())
}

pub(crate) fn format_volume_path(letter: char) -> String {
    format!(r"\\.\{}:", letter.to_ascii_uppercase())
}

/// Queries physical and virtual memory usage via `GlobalMemoryStatusEx`.
pub fn get_memory_info() -> Result<MemoryInfo, String> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return Err(last_win32_error());
    }
    Ok(MemoryInfo {
        physical: MemoryStats::new(
            status.ullAvailPhys,
            status.ullTotalPhys,
            Some(status.dwMemoryLoad.min(100) as u8),
        ),
        virtual_mem: MemoryStats::new(status.ullAvailPageFile, status.ullTotalPageFile, None),
    })
}

/// Detects the true Windows version (unaffected by compatibility shims) via `RtlGetVersion`.
pub fn get_os_version() -> OsVersion {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    let status = unsafe { RtlGetVersion(&mut info) };

    let is_64_bit = if cfg!(target_pointer_width = "64") {
        true
    } else {
        let mut proc_machine = 0u16;
        let mut native_machine = 0u16;
        let ok =
            unsafe { IsWow64Process2(GetCurrentProcess(), &mut proc_machine, &mut native_machine) };
        ok != 0
            && (native_machine == IMAGE_FILE_MACHINE_AMD64
                || native_machine == IMAGE_FILE_MACHINE_ARM64)
    };

    if status == 0 {
        OsVersion::from_version(
            info.dwMajorVersion,
            info.dwMinorVersion,
            info.dwBuildNumber,
            is_64_bit,
        )
    } else {
        OsVersion::from_version(0, 0, 0, is_64_bit)
    }
}

/// Sets process priority class, priority boost, and calling thread priority.
pub fn set_process_priority(priority: Priority) {
    let (class, thread_prio, disable_boost) = match priority {
        Priority::Low => (IDLE_PRIORITY_CLASS, THREAD_PRIORITY_LOWEST, 1),
        Priority::Normal => (NORMAL_PRIORITY_CLASS, THREAD_PRIORITY_NORMAL, 0),
        Priority::High => (HIGH_PRIORITY_CLASS, THREAD_PRIORITY_HIGHEST, 0),
    };

    unsafe {
        let proc = GetCurrentProcess();
        let thread = GetCurrentThread();
        SetProcessPriorityBoost(proc, disable_boost);
        SetPriorityClass(proc, class);
        SetThreadPriorityBoost(thread, disable_boost);
        SetThreadPriority(thread, thread_prio);
    }
}

fn enable_privilege(privilege_name: &str) -> Result<(), String> {
    let mut raw_token: HANDLE = ptr::null_mut();
    if unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES,
            &mut raw_token,
        )
    } == 0
    {
        return Err(format!("OpenProcessToken failed: {}", last_win32_error()));
    }
    let token = OwnedHandle::new(raw_token)
        .ok_or_else(|| "OpenProcessToken returned null handle".to_string())?;

    let wide_name = to_wide(privilege_name);
    let mut luid = LUID::default();
    if unsafe { LookupPrivilegeValueW(ptr::null(), wide_name.as_ptr(), &mut luid) } == 0 {
        return Err(format!(
            "LookupPrivilegeValueW({privilege_name}) failed: {}",
            last_win32_error()
        ));
    }

    let tp = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };

    if unsafe { AdjustTokenPrivileges(token.0, 0, &tp, 0, ptr::null_mut(), ptr::null_mut()) } == 0 {
        return Err(format!(
            "AdjustTokenPrivileges({privilege_name}) failed: {}",
            last_win32_error()
        ));
    }

    // AdjustTokenPrivileges can return TRUE with ERROR_NOT_ALL_ASSIGNED when un-elevated.
    let err = unsafe { GetLastError() };
    if err != ERROR_SUCCESS {
        if err == ERROR_NOT_ALL_ASSIGNED {
            return Err(format!(
                "Administrator privileges required ({privilege_name})"
            ));
        }
        return Err(format!(
            "AdjustTokenPrivileges({privilege_name}) error: {}",
            win32_error_message(err)
        ));
    }
    Ok(())
}

fn nt_set_info<T>(class: i32, payload: &T) -> Result<(), String> {
    let status = unsafe {
        NtSetSystemInformation(
            class,
            payload as *const T as *const c_void,
            size_of::<T>() as u32,
        )
    };
    if status != 0 {
        Err(ntstatus_error(status))
    } else {
        Ok(())
    }
}

fn optimize_working_set(os: &OsVersion, exclusions: &BTreeSet<String>) -> Result<(), String> {
    if !os.has_working_set {
        return Err("Working set optimization is not supported on this OS version".into());
    }

    if exclusions.is_empty() {
        enable_privilege(Constants::SE_PROF_SINGLE_PROCESS_NAME)?;
        return nt_set_info(
            Constants::SYS_MEMORY_LIST_INFO,
            &Constants::MEM_LIST_EMPTY_WORKING_SETS,
        );
    }

    enable_privilege(Constants::SE_DEBUG_NAME)?;
    let snap = OwnedHandle::new(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) })
        .ok_or_else(|| format!("CreateToolhelp32Snapshot failed: {}", last_win32_error()))?;

    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut errors = Vec::new();

    if unsafe { Process32FirstW(snap.0, &mut entry) } != 0 {
        loop {
            if entry.th32ProcessID != 0 {
                let exe_name = from_wide_nul(&entry.szExeFile);
                if !is_process_excluded(&exe_name, exclusions) {
                    let proc_handle = OwnedHandle::new(unsafe {
                        OpenProcess(
                            PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA,
                            0,
                            entry.th32ProcessID,
                        )
                    });
                    match proc_handle {
                        Some(h) => {
                            if unsafe { EmptyWorkingSet(h.0) } == 0 {
                                let err = unsafe { GetLastError() };
                                if err != ERROR_ACCESS_DENIED && err != ERROR_INVALID_PARAMETER {
                                    errors
                                        .push(format!("{exe_name}: {}", win32_error_message(err)));
                                }
                            }
                        }
                        None => {
                            let err = unsafe { GetLastError() };
                            if err != ERROR_ACCESS_DENIED && err != ERROR_INVALID_PARAMETER {
                                errors.push(format!("{exe_name}: {}", win32_error_message(err)));
                            }
                        }
                    }
                }
            }

            if unsafe { Process32NextW(snap.0, &mut entry) } == 0 {
                break;
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(" | "))
    }
}

fn optimize_system_file_cache(os: &OsVersion) -> Result<(), String> {
    if !os.has_system_file_cache {
        return Err("System file cache optimization is not supported on this OS version".into());
    }
    enable_privilege(Constants::SE_INCREASE_QUOTA_NAME)?;

    if os.is_64_bit {
        let info = SystemFileCacheInformation64 {
            minimum_working_set: -1,
            maximum_working_set: -1,
            ..Default::default()
        };
        nt_set_info(Constants::SYS_FILE_CACHE_INFO, &info)?;
    } else {
        let info = SystemFileCacheInformation32 {
            minimum_working_set: i32::MAX,
            maximum_working_set: i32::MAX,
            ..Default::default()
        };
        nt_set_info(Constants::SYS_FILE_CACHE_INFO, &info)?;
    }

    if unsafe { SetSystemFileCacheSize(usize::MAX, usize::MAX, 0) } == 0 {
        return Err(last_win32_error());
    }
    Ok(())
}

fn optimize_modified_page_list(os: &OsVersion) -> Result<(), String> {
    if !os.has_modified_page_list {
        return Err("Modified page list optimization is not supported on this OS version".into());
    }
    enable_privilege(Constants::SE_PROF_SINGLE_PROCESS_NAME)?;
    nt_set_info(
        Constants::SYS_MEMORY_LIST_INFO,
        &Constants::MEM_LIST_FLUSH_MODIFIED_LIST,
    )
}

fn optimize_standby_list(os: &OsVersion, low_priority: bool) -> Result<(), String> {
    if !os.has_standby_list {
        return Err("Standby list optimization is not supported on this OS version".into());
    }
    enable_privilege(Constants::SE_PROF_SINGLE_PROCESS_NAME)?;
    let cmd = if low_priority {
        Constants::MEM_LIST_PURGE_LOW_PRIORITY_STANDBY_LIST
    } else {
        Constants::MEM_LIST_PURGE_STANDBY_LIST
    };
    nt_set_info(Constants::SYS_MEMORY_LIST_INFO, &cmd)
}

fn optimize_combined_page_list(os: &OsVersion) -> Result<(), String> {
    if !os.has_combined_page_list {
        return Err("Combined page list optimization is not supported on this OS version".into());
    }
    enable_privilege(Constants::SE_PROF_SINGLE_PROCESS_NAME)?;
    let info = MemoryCombineInformationEx::default();
    nt_set_info(Constants::SYS_COMBINE_PHYSICAL_MEMORY_INFO, &info)
}

fn optimize_registry_cache(os: &OsVersion) -> Result<(), String> {
    if !os.has_registry_hive {
        return Err("Registry cache optimization is not supported on this OS version".into());
    }
    let status = unsafe {
        NtSetSystemInformation(Constants::SYS_REGISTRY_RECONCILIATION_INFO, ptr::null(), 0)
    };
    if status != 0 {
        Err(ntstatus_error(status))
    } else {
        Ok(())
    }
}

fn optimize_modified_file_cache(os: &OsVersion) -> Result<(), String> {
    if !os.has_modified_file_cache {
        return Err("Modified file cache optimization is not supported on this OS version".into());
    }

    let mask = unsafe { GetLogicalDrives() };
    for letter in drive_letters_from_mask(mask) {
        let root_w = to_wide(&format_drive_root(letter));
        if unsafe { GetDriveTypeW(root_w.as_ptr()) } != DRIVE_FIXED {
            continue;
        }

        let volume_w = to_wide(&format_volume_path(letter));
        let Some(handle) = OwnedHandle::new(unsafe {
            CreateFileW(
                volume_w.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_NO_BUFFERING,
                ptr::null_mut(),
            )
        }) else {
            continue;
        };

        let mut bytes_returned = 0u32;
        if os.is_windows_7_or_greater {
            let dummy = 0u8;
            unsafe {
                DeviceIoControl(
                    handle.0,
                    Constants::FSCTL_RESET_WRITE_ORDER,
                    &dummy as *const u8 as *const c_void,
                    1,
                    ptr::null_mut(),
                    0,
                    &mut bytes_returned,
                    ptr::null_mut(),
                );
            }
            if os.is_windows_8_or_greater {
                unsafe {
                    DeviceIoControl(
                        handle.0,
                        Constants::FSCTL_DISCARD_VOLUME_CACHE,
                        ptr::null(),
                        0,
                        ptr::null_mut(),
                        0,
                        &mut bytes_returned,
                        ptr::null_mut(),
                    );
                }
            }
        }

        if unsafe { FlushFileBuffers(handle.0) } == 0 {
            return Err(format!("{letter}: {}", last_win32_error()));
        }
    }
    Ok(())
}

/// Executes memory optimization across all selected areas, reporting progress and freed bytes.
/// Progress callback receives `(1..=N+1, step_key)` where `step_key` matches localization JSON keys.
pub fn optimize(
    reason: OptimizationReason,
    areas: MemoryArea,
    exclusions: &BTreeSet<String>,
    os: &OsVersion,
    mut on_progress: impl FnMut(u8, &str),
) -> OptimizationResult {
    let areas = areas.normalize_standby();
    if areas.is_empty() {
        return OptimizationResult {
            reason,
            duration_secs: 0.0,
            succeeded: Vec::new(),
            failed: Vec::new(),
            physical_freed_bytes: 0,
            virtual_freed_bytes: 0,
        };
    }

    let total_start = Instant::now();
    let before = get_memory_info().unwrap_or_default();
    let mut succeeded = Vec::new();
    let mut failed = Vec::new();
    let mut step: u8 = 0;

    let mut run_step = |area: MemoryArea, name: &str, f: &dyn Fn() -> Result<(), String>| {
        step = step.saturating_add(1);
        on_progress(step, name);
        let started = Instant::now();
        match f() {
            Ok(()) => succeeded.push(AreaResult {
                area,
                name: name.to_string(),
                duration_secs: started.elapsed().as_secs_f64(),
                error: None,
            }),
            Err(err) => failed.push(AreaResult {
                area,
                name: name.to_string(),
                duration_secs: started.elapsed().as_secs_f64(),
                error: Some(err),
            }),
        }
    };

    if areas.contains(MemoryArea::WORKING_SET) {
        run_step(MemoryArea::WORKING_SET, "WorkingSet", &|| {
            optimize_working_set(os, exclusions)
        });
    }
    if areas.contains(MemoryArea::SYSTEM_FILE_CACHE) {
        run_step(MemoryArea::SYSTEM_FILE_CACHE, "SystemFileCache", &|| {
            optimize_system_file_cache(os)
        });
    }
    if areas.contains(MemoryArea::MODIFIED_PAGE_LIST) {
        run_step(MemoryArea::MODIFIED_PAGE_LIST, "ModifiedPageList", &|| {
            optimize_modified_page_list(os)
        });
    }
    if areas.contains(MemoryArea::STANDBY_LIST) {
        run_step(MemoryArea::STANDBY_LIST, "StandbyList", &|| {
            optimize_standby_list(os, false)
        });
    } else if areas.contains(MemoryArea::STANDBY_LIST_LOW_PRIORITY) {
        run_step(
            MemoryArea::STANDBY_LIST_LOW_PRIORITY,
            "StandbyListLowPriority",
            &|| optimize_standby_list(os, true),
        );
    }
    if areas.contains(MemoryArea::COMBINED_PAGE_LIST) {
        run_step(MemoryArea::COMBINED_PAGE_LIST, "CombinedPageList", &|| {
            optimize_combined_page_list(os)
        });
    }
    if areas.contains(MemoryArea::REGISTRY_CACHE) {
        run_step(MemoryArea::REGISTRY_CACHE, "RegistryCache", &|| {
            optimize_registry_cache(os)
        });
    }
    if areas.contains(MemoryArea::MODIFIED_FILE_CACHE) {
        run_step(
            MemoryArea::MODIFIED_FILE_CACHE,
            "ModifiedFileCache",
            &|| optimize_modified_file_cache(os),
        );
    }

    // Final step mirrors C# App.ReleaseMemory() by trimming this process's own working set.
    step = step.saturating_add(1);
    on_progress(step, "GarbageCollector");
    unsafe {
        EmptyWorkingSet(GetCurrentProcess());
    }

    let after = get_memory_info().unwrap_or(before);
    let duration_secs = total_start.elapsed().as_secs_f64();

    if !succeeded.is_empty() {
        let names: Vec<&str> = succeeded.iter().map(|r| r.name.as_str()).collect();
        log_event(
            LogLevel::Information,
            &format!(
                "Memory optimized ({reason:?}, {duration_secs:.1}s): {}",
                names.join(", ")
            ),
        );
    }
    if !failed.is_empty() {
        let errs: Vec<String> = failed
            .iter()
            .map(|r| format!("{}: {}", r.name, r.error.as_deref().unwrap_or("unknown")))
            .collect();
        log_event(
            LogLevel::Error,
            &format!(
                "Memory optimization errors ({reason:?}): {}",
                errs.join(" | ")
            ),
        );
    }

    OptimizationResult {
        reason,
        duration_secs,
        succeeded,
        failed,
        physical_freed_bytes: after
            .physical
            .free
            .bytes
            .saturating_sub(before.physical.free.bytes),
        virtual_freed_bytes: after
            .virtual_mem
            .free
            .bytes
            .saturating_sub(before.virtual_mem.free.bytes),
    }
}

/// Lists unique, sorted, lowercase running process names without `.exe`.
pub fn list_running_processes() -> Vec<String> {
    let Some(snap) = OwnedHandle::new(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) })
    else {
        return Vec::new();
    };

    let mut set = BTreeSet::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };

    if unsafe { Process32FirstW(snap.0, &mut entry) } != 0 {
        loop {
            if entry.th32ProcessID != 0 {
                let norm = normalize_process_name(&from_wide_nul(&entry.szExeFile));
                if !norm.is_empty() {
                    set.insert(norm);
                }
            }
            if unsafe { Process32NextW(snap.0, &mut entry) } == 0 {
                break;
            }
        }
    }

    set.into_iter().collect()
}

/// Attaches to the parent console (for CLI flags in a GUI-subsystem binary). Returns `true` if console output is usable.
pub fn attach_parent_console() -> bool {
    let attached = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } != 0;
    let std_out = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    let usable = attached || (!std_out.is_null() && std_out != INVALID_HANDLE_VALUE);
    if usable {
        CONSOLE_ENABLED.store(true, Ordering::Relaxed);
    }
    usable
}

/// Logs a message to the Windows Event Log (`"Windows Memory Cleaner"`) and stdout/stderr when console output is enabled.
pub fn log_event(level: LogLevel, message: &str) {
    if CONSOLE_ENABLED.load(Ordering::Relaxed) && !message.is_empty() {
        match level {
            LogLevel::Error | LogLevel::Warning => {
                let _ = writeln!(std::io::stderr(), "{message}");
            }
            LogLevel::Debug | LogLevel::Information => {
                let _ = writeln!(std::io::stdout(), "{message}");
            }
        }
    }

    let source_w = to_wide(Constants::APP_TITLE);
    let msg_w = to_wide(message);
    let h_log = unsafe { RegisterEventSourceW(ptr::null(), source_w.as_ptr()) };
    if !h_log.is_null() {
        let event_type = match level {
            LogLevel::Debug | LogLevel::Information => EVENTLOG_INFORMATION_TYPE,
            LogLevel::Warning => EVENTLOG_WARNING_TYPE,
            LogLevel::Error => EVENTLOG_ERROR_TYPE,
        };
        let strings = [msg_w.as_ptr()];
        unsafe {
            ReportEventW(
                h_log,
                event_type,
                0,
                0,
                ptr::null_mut(),
                1,
                0,
                strings.as_ptr(),
                ptr::null(),
            );
            DeregisterEventSource(h_log);
        }
    }
}

/// Acquires a named single-instance mutex. Returns `Ok(Some(guard))` if primary, `Ok(None)` if already running.
pub fn acquire_single_instance_mutex(id: &str) -> Result<Option<SingleInstanceGuard>, String> {
    let name_w = to_wide(id);
    let handle = unsafe { CreateMutexW(ptr::null(), 0, name_w.as_ptr()) };
    if handle.is_null() {
        return Err(last_win32_error());
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            CloseHandle(handle);
        }
        return Ok(None);
    }
    Ok(Some(SingleInstanceGuard(handle)))
}

struct EnumWindowMatch<'a> {
    prefix_lower: &'a str,
    current_pid: u32,
    found: windows_sys::Win32::Foundation::HWND,
}

unsafe extern "system" fn enum_window_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> BOOL {
    let state = unsafe { &mut *(lparam as *mut EnumWindowMatch<'_>) };
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return 1;
    }

    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 || pid == state.current_pid {
        return 1;
    }

    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if len > 0 {
        let text = String::from_utf16_lossy(&buf[..len as usize]);
        if text.to_lowercase().starts_with(state.prefix_lower) {
            state.found = hwnd;
            return 0;
        }
    }
    1
}

/// Restores and brings an existing visible instance window to the foreground.
pub fn activate_existing_instance(title: &str) -> bool {
    let title_w = to_wide(title);
    let mut hwnd = unsafe { FindWindowW(ptr::null(), title_w.as_ptr()) };
    if hwnd.is_null() || unsafe { IsWindowVisible(hwnd) } == 0 {
        let prefix_lower = title.to_lowercase();
        let mut search = EnumWindowMatch {
            prefix_lower: &prefix_lower,
            current_pid: unsafe { GetCurrentProcessId() },
            found: ptr::null_mut(),
        };
        unsafe {
            EnumWindows(
                Some(enum_window_proc),
                &mut search as *mut EnumWindowMatch<'_> as isize,
            );
        }
        hwnd = search.found;
    }

    if hwnd.is_null() || unsafe { IsWindowVisible(hwnd) } == 0 {
        return false;
    }

    let mut pid = 0u32;
    if unsafe { GetWindowThreadProcessId(hwnd, &mut pid) } != 0 && pid != 0 {
        unsafe {
            AllowSetForegroundWindow(pid);
        }
    }
    unsafe {
        ShowWindowAsync(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd);
    }
    true
}

/// Terminates all other running instances matching the current executable name (used by `/Reset`).
pub fn kill_other_instances() -> usize {
    let current_pid = unsafe { GetCurrentProcessId() };
    let target_name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .map(|s| normalize_process_name(&s))
        .unwrap_or_else(|| normalize_process_name(Constants::APP_NAME));

    let Some(snap) = OwnedHandle::new(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) })
    else {
        return 0;
    };

    let mut killed = 0;
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };

    if unsafe { Process32FirstW(snap.0, &mut entry) } != 0 {
        loop {
            if entry.th32ProcessID != 0 && entry.th32ProcessID != current_pid {
                let proc_name = normalize_process_name(&from_wide_nul(&entry.szExeFile));
                if proc_name == target_name
                    && let Some(proc_h) = OwnedHandle::new(unsafe {
                        OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, 0, entry.th32ProcessID)
                    })
                    && unsafe { TerminateProcess(proc_h.0, 1) } != 0
                {
                    unsafe {
                        WaitForSingleObject(proc_h.0, 5000);
                    }
                    killed += 1;
                }
            }
            if unsafe { Process32NextW(snap.0, &mut entry) } == 0 {
                break;
            }
        }
    }
    killed
}

pub(crate) fn format_sid_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 8 {
        return None;
    }
    let revision = bytes[0];
    let sub_count = bytes[1] as usize;
    if bytes.len() < 8 + sub_count * 4 {
        return None;
    }
    let authority: u64 = ((bytes[2] as u64) << 40)
        | ((bytes[3] as u64) << 32)
        | ((bytes[4] as u64) << 24)
        | ((bytes[5] as u64) << 16)
        | ((bytes[6] as u64) << 8)
        | (bytes[7] as u64);

    let mut out = format!("S-{revision}-{authority}");
    for idx in 0..sub_count {
        let start = 8 + idx * 4;
        let sub = u32::from_le_bytes([
            bytes[start],
            bytes[start + 1],
            bytes[start + 2],
            bytes[start + 3],
        ]);
        out.push('-');
        out.push_str(&sub.to_string());
    }
    Some(out)
}

fn current_user_sid() -> Option<String> {
    let mut raw_token: HANDLE = ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw_token) } == 0 {
        return None;
    }
    let token = OwnedHandle::new(raw_token)?;

    let mut needed = 0u32;
    unsafe {
        GetTokenInformation(token.0, TokenUser, ptr::null_mut(), 0, &mut needed);
    }
    if needed == 0 {
        return None;
    }

    let mut buf = vec![0u8; needed as usize];
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            buf.as_mut_ptr() as *mut c_void,
            needed,
            &mut needed,
        )
    } == 0
    {
        return None;
    }

    let valid_len = (needed as usize).min(buf.len());
    if valid_len < size_of::<TOKEN_USER>() {
        return None;
    }
    let token_user = unsafe { ptr::read_unaligned(buf.as_ptr() as *const TOKEN_USER) };
    let sid_addr = token_user.User.Sid as usize;
    let buf_start = buf.as_ptr() as usize;
    let offset = sid_addr.checked_sub(buf_start)?;
    if offset >= valid_len {
        return None;
    }
    format_sid_bytes(&buf[offset..valid_len])
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn current_local_iso_timestamp() -> String {
    let mut st = SYSTEMTIME::default();
    unsafe {
        GetLocalTime(&mut st);
    }
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

pub(crate) fn build_startup_task_xml(
    app_title: &str,
    exe_path: &Path,
    user_sid: &str,
    author: &str,
    timestamp: &str,
) -> String {
    let title = xml_escape(app_title);
    let exe = xml_escape(&exe_path.to_string_lossy());
    let sid = xml_escape(user_sid);
    let auth = xml_escape(author);
    let date = xml_escape(timestamp);

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>{auth}</Author>
    <Description>Runs {title} at logon.</Description>
    <Date>{date}</Date>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <WaitTimeout>PT10M</WaitTimeout>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>&quot;{exe}&quot;</Command>
    </Exec>
  </Actions>
</Task>"#
    )
}

/// Registers or removes the Task Scheduler logon task (with `/SC ONLOGON` fallback).
pub fn set_run_on_startup(enable: bool, app_title: &str, exe_path: &Path) -> Result<(), String> {
    if !enable {
        let output = Command::new("schtasks")
            .args(["/DELETE", "/F", "/TN", app_title])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Failed to invoke schtasks /DELETE: {e}"))?;
        // Missing task on disable is benign.
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !stderr.to_lowercase().contains("cannot find") {
                log_event(
                    LogLevel::Debug,
                    &format!("schtasks /DELETE output: {}", stderr.trim()),
                );
            }
        }
        return Ok(());
    }

    let username = std::env::var("USERNAME").unwrap_or_default();
    let mut xml_created = false;

    if let Some(sid) = current_user_sid() {
        let author = format!("WMC {} ({username})", Constants::APP_VERSION);
        let xml = build_startup_task_xml(
            app_title,
            exe_path,
            &sid,
            &author,
            &current_local_iso_timestamp(),
        );
        let temp_xml = std::env::temp_dir().join(format!("wmc_startup_{}.xml", std::process::id()));
        if std::fs::write(&temp_xml, xml.as_bytes()).is_ok() {
            let xml_str = temp_xml.to_string_lossy().into_owned();
            let res = Command::new("schtasks")
                .args(["/CREATE", "/F", "/TN", app_title, "/XML", &xml_str])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            let _ = std::fs::remove_file(&temp_xml);

            if let Ok(out) = res {
                if out.status.success() {
                    xml_created = true;
                } else {
                    log_event(
                        LogLevel::Warning,
                        &format!(
                            "XML startup task creation failed (attempting fallback): {}",
                            String::from_utf8_lossy(&out.stderr).trim()
                        ),
                    );
                }
            }
        }
    }

    if xml_created {
        return Ok(());
    }

    let tr = format!("\"{}\"", exe_path.to_string_lossy());
    let mut cmd = Command::new("schtasks");
    cmd.args([
        "/CREATE", "/F", "/SC", "ONLOGON", "/TN", app_title, "/TR", &tr,
    ]);
    if !username.is_empty() {
        cmd.args(["/RU", &username]);
    }
    let output = cmd
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to invoke schtasks fallback: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "schtasks fallback failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

// Minimal COM vtable wrappers for IShellLinkW + IPersistFile (windows-sys does not emit COM interface traits).
#[repr(C)]
struct IUnknownVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IShellLinkWVtbl {
    base: IUnknownVtbl,
    get_path: *const c_void,
    get_id_list: *const c_void,
    set_id_list: *const c_void,
    get_description: *const c_void,
    set_description: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
    get_working_directory: *const c_void,
    set_working_directory: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
    get_arguments: *const c_void,
    set_arguments: *const c_void,
    get_hotkey: *const c_void,
    set_hotkey: *const c_void,
    get_show_cmd: *const c_void,
    set_show_cmd: *const c_void,
    get_icon_location: *const c_void,
    set_icon_location: *const c_void,
    set_relative_path: *const c_void,
    resolve: *const c_void,
    set_path: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
}

#[repr(C)]
struct IPersistFileVtbl {
    base: IUnknownVtbl,
    get_class_id: *const c_void,
    is_dirty: *const c_void,
    load: *const c_void,
    save: unsafe extern "system" fn(*mut c_void, PCWSTR, BOOL) -> HRESULT,
    save_completed: *const c_void,
    get_cur_file: *const c_void,
}

struct ComPtr(*mut c_void);

impl ComPtr {
    unsafe fn vtbl<T>(&self) -> &T {
        unsafe { &*(*(self.0 as *const *const T)) }
    }
}

impl Drop for ComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let vtbl = self.vtbl::<IUnknownVtbl>();
                (vtbl.release)(self.0);
            }
        }
    }
}

struct CoInitGuard(bool);

impl Drop for CoInitGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

fn start_menu_programs_dir() -> Result<PathBuf, String> {
    let mut raw: PWSTR = ptr::null_mut();
    let hr = unsafe { SHGetKnownFolderPath(&FOLDERID_Programs, 0, ptr::null_mut(), &mut raw) };
    if hr >= 0 && !raw.is_null() {
        let mut len = 0usize;
        unsafe {
            while *raw.add(len) != 0 {
                len += 1;
            }
            let path_str = String::from_utf16_lossy(std::slice::from_raw_parts(raw, len));
            CoTaskMemFree(raw as *const c_void);
            return Ok(PathBuf::from(path_str));
        }
    }
    let appdata = std::env::var("APPDATA")
        .map_err(|_| "Could not resolve Start Menu Programs folder".to_string())?;
    Ok(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"))
}

pub(crate) fn create_shortcut_at(
    shortcut_path: &Path,
    app_title: &str,
    exe_path: &Path,
) -> Result<(), String> {
    let hr_init = unsafe { CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) };
    let should_uninit = hr_init == S_OK || hr_init == S_FALSE;
    if hr_init < 0 && hr_init != RPC_E_CHANGED_MODE {
        return Err(format!("CoInitializeEx failed: 0x{:08X}", hr_init as u32));
    }
    let _co_guard = CoInitGuard(should_uninit);

    let mut link_raw: *mut c_void = ptr::null_mut();
    let hr = unsafe {
        CoCreateInstance(
            &ShellLink,
            ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_ISHELL_LINK_W,
            &mut link_raw,
        )
    };
    if hr < 0 || link_raw.is_null() {
        return Err(format!(
            "CoCreateInstance(ShellLink) failed: 0x{:08X}",
            hr as u32
        ));
    }
    let link = ComPtr(link_raw);

    let desc_w = to_wide(app_title);
    let exe_w = path_to_wide(exe_path);
    let work_dir_w = exe_path
        .parent()
        .map(path_to_wide)
        .unwrap_or_else(|| to_wide(""));
    let lnk_w = path_to_wide(shortcut_path);

    let vtbl = unsafe { link.vtbl::<IShellLinkWVtbl>() };
    let hr = unsafe { (vtbl.set_description)(link.0, desc_w.as_ptr()) };
    if hr < 0 {
        return Err(format!(
            "IShellLinkW::SetDescription failed: 0x{:08X}",
            hr as u32
        ));
    }
    let hr = unsafe { (vtbl.set_path)(link.0, exe_w.as_ptr()) };
    if hr < 0 {
        return Err(format!("IShellLinkW::SetPath failed: 0x{:08X}", hr as u32));
    }
    let hr = unsafe { (vtbl.set_working_directory)(link.0, work_dir_w.as_ptr()) };
    if hr < 0 {
        return Err(format!(
            "IShellLinkW::SetWorkingDirectory failed: 0x{:08X}",
            hr as u32
        ));
    }

    let mut persist_raw: *mut c_void = ptr::null_mut();
    let hr = unsafe { (vtbl.base.query_interface)(link.0, &IID_IPERSIST_FILE, &mut persist_raw) };
    if hr < 0 || persist_raw.is_null() {
        return Err(format!(
            "QueryInterface(IPersistFile) failed: 0x{:08X}",
            hr as u32
        ));
    }
    let persist = ComPtr(persist_raw);
    let persist_vtbl = unsafe { persist.vtbl::<IPersistFileVtbl>() };
    let hr = unsafe { (persist_vtbl.save)(persist.0, lnk_w.as_ptr(), 0) };
    if hr < 0 {
        return Err(format!("IPersistFile::Save failed: 0x{:08X}", hr as u32));
    }
    Ok(())
}

/// Creates or deletes the Start Menu `.lnk` shortcut via Win32 COM `IShellLinkW`.
pub fn set_start_menu_shortcut(
    create: bool,
    app_title: &str,
    exe_path: &Path,
) -> Result<(), String> {
    let shortcut_path = start_menu_programs_dir()?.join(format!("{app_title}.lnk"));
    if !create {
        if shortcut_path.exists() {
            std::fs::remove_file(&shortcut_path)
                .map_err(|e| format!("Failed to remove shortcut: {e}"))?;
        }
        return Ok(());
    }
    create_shortcut_at(&shortcut_path, app_title, exe_path)
}

/// Checks whether the `WinMemoryCleaner` Windows Service is currently registered in SCM.
pub fn is_service_installed() -> bool {
    let Some(scm) =
        OwnedScHandle::new(unsafe { OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_CONNECT) })
    else {
        return false;
    };
    let name_w = to_wide(Constants::APP_NAME);
    OwnedScHandle::new(unsafe { OpenServiceW(scm.0, name_w.as_ptr(), SERVICE_QUERY_STATUS) })
        .is_some()
}

/// Installs and starts the `WinMemoryCleaner` Windows Service (replacing any existing installation).
pub fn install_service() -> Result<(), String> {
    let exe_path = std::env::current_exe()
        .map_err(|e| format!("Failed to resolve current executable path: {e}"))?;
    install_service_with_exe(&exe_path)
}

fn install_service_with_exe(exe_path: &Path) -> Result<(), String> {
    let _ = uninstall_service();

    let scm = OwnedScHandle::new(unsafe {
        OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_CREATE_SERVICE)
    })
    .ok_or_else(|| format!("OpenSCManagerW failed: {}", last_win32_error()))?;

    let name_w = to_wide(Constants::APP_NAME);
    let display_w = to_wide(Constants::APP_TITLE);
    let bin_path_w = to_wide(&format!("\"{}\" /Service", exe_path.to_string_lossy()));

    let svc = OwnedScHandle::new(unsafe {
        CreateServiceW(
            scm.0,
            name_w.as_ptr(),
            display_w.as_ptr(),
            SERVICE_ALL_ACCESS_MASK,
            SERVICE_WIN32_OWN_PROCESS,
            SERVICE_AUTO_START,
            SERVICE_ERROR_NORMAL,
            bin_path_w.as_ptr(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
        )
    })
    .ok_or_else(|| format!("CreateServiceW failed: {}", last_win32_error()))?;

    let mut desc_w = to_wide(Constants::REPO_URL);
    let desc = SERVICE_DESCRIPTIONW {
        lpDescription: desc_w.as_mut_ptr(),
    };
    unsafe {
        ChangeServiceConfig2W(
            svc.0,
            SERVICE_CONFIG_DESCRIPTION,
            &desc as *const _ as *const c_void,
        );
    }

    let delayed = SERVICE_DELAYED_AUTO_START_INFO {
        fDelayedAutostart: 1,
    };
    unsafe {
        ChangeServiceConfig2W(
            svc.0,
            SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
            &delayed as *const _ as *const c_void,
        );
    }

    let _ = set_run_on_startup(false, Constants::APP_TITLE, exe_path);

    if unsafe { StartServiceW(svc.0, 0, ptr::null()) } == 0 {
        return Err(format!("StartServiceW failed: {}", last_win32_error()));
    }
    Ok(())
}

/// Stops and uninstalls the `WinMemoryCleaner` Windows Service if present.
pub fn uninstall_service() -> Result<(), String> {
    let scm =
        OwnedScHandle::new(unsafe { OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_CONNECT) })
            .ok_or_else(|| format!("OpenSCManagerW failed: {}", last_win32_error()))?;

    let name_w = to_wide(Constants::APP_NAME);
    let raw_svc = unsafe {
        OpenServiceW(
            scm.0,
            name_w.as_ptr(),
            SERVICE_STOP | SERVICE_QUERY_STATUS | DELETE_ACCESS,
        )
    };
    let Some(svc) = OwnedScHandle::new(raw_svc) else {
        let err = unsafe { GetLastError() };
        if err == ERROR_SERVICE_DOES_NOT_EXIST {
            return Ok(());
        }
        return Err(format!("OpenServiceW failed: {}", win32_error_message(err)));
    };

    let mut status = SERVICE_STATUS::default();
    if unsafe { QueryServiceStatus(svc.0, &mut status) } != 0
        && status.dwCurrentState != SERVICE_STOPPED
    {
        unsafe {
            ControlService(svc.0, SERVICE_CONTROL_STOP, &mut status);
        }
        for _ in 0..50 {
            if unsafe { QueryServiceStatus(svc.0, &mut status) } == 0
                || status.dwCurrentState == SERVICE_STOPPED
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    if unsafe { DeleteService(svc.0) } == 0 {
        return Err(format!("DeleteService failed: {}", last_win32_error()));
    }
    Ok(())
}

static SERVICE_TICK_FN: Mutex<Option<Box<dyn FnMut() + Send>>> = Mutex::new(None);
static SERVICE_STATUS_HANDLE_RAW: AtomicIsize = AtomicIsize::new(0);

fn service_stop_signal() -> &'static (Mutex<bool>, Condvar) {
    static STOP_SIGNAL: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();
    STOP_SIGNAL.get_or_init(|| (Mutex::new(false), Condvar::new()))
}

fn report_service_status(state: u32, exit_code: u32, wait_hint: u32) {
    let raw = SERVICE_STATUS_HANDLE_RAW.load(Ordering::Acquire);
    if raw == 0 {
        return;
    }
    let controls_accepted = if state == SERVICE_START_PENDING || state == SERVICE_STOPPED {
        0
    } else {
        SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
    };
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: controls_accepted,
        dwWin32ExitCode: exit_code,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: wait_hint,
    };
    unsafe {
        SetServiceStatus(raw as SERVICE_STATUS_HANDLE, &status);
    }
}

unsafe extern "system" fn service_ctrl_handler(
    control: u32,
    _event_type: u32,
    _event_data: *mut c_void,
    _context: *mut c_void,
) -> u32 {
    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            report_service_status(SERVICE_STOP_PENDING, 0, 5000);
            let (lock, cvar) = service_stop_signal();
            if let Ok(mut stopped) = lock.lock() {
                *stopped = true;
                cvar.notify_all();
            }
            ERROR_SUCCESS
        }
        SERVICE_CONTROL_INTERROGATE => ERROR_SUCCESS,
        _ => ERROR_CALL_NOT_IMPLEMENTED,
    }
}

unsafe extern "system" fn service_main(_argc: u32, _argv: *mut PWSTR) {
    let name_w = to_wide(Constants::APP_NAME);
    let handle = unsafe {
        RegisterServiceCtrlHandlerExW(name_w.as_ptr(), Some(service_ctrl_handler), ptr::null())
    };
    if handle.is_null() {
        return;
    }
    SERVICE_STATUS_HANDLE_RAW.store(handle as isize, Ordering::Release);
    report_service_status(SERVICE_RUNNING, 0, 0);

    let (lock, cvar) = service_stop_signal();
    loop {
        let should_stop = match lock.lock() {
            Ok(guard) => {
                if *guard {
                    true
                } else {
                    match cvar.wait_timeout(guard, Duration::from_secs(60)) {
                        Ok((g, _)) => *g,
                        Err(poisoned) => *poisoned.into_inner().0,
                    }
                }
            }
            Err(_) => true,
        };
        if should_stop {
            break;
        }

        // Catch panics inside tick_fn so unwinding never crosses extern "system" FFI.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Ok(mut slot) = SERVICE_TICK_FN.lock()
                && let Some(cb) = slot.as_mut()
            {
                cb();
            }
        }));
    }

    report_service_status(SERVICE_STOP_PENDING, 0, 1000);
    if let Ok(mut slot) = SERVICE_TICK_FN.lock() {
        *slot = None;
    }
    report_service_status(SERVICE_STOPPED, 0, 0);
    SERVICE_STATUS_HANDLE_RAW.store(0, Ordering::Release);
}

/// Runs the Windows Service control dispatcher, invoking `tick_fn` every 60 seconds until stopped.
pub fn run_windows_service<F>(tick_fn: F) -> Result<(), String>
where
    F: FnMut() + Send + 'static,
{
    {
        let (lock, _) = service_stop_signal();
        if let Ok(mut stopped) = lock.lock() {
            *stopped = false;
        }
    }
    {
        let mut slot = SERVICE_TICK_FN
            .lock()
            .map_err(|_| "Service callback mutex poisoned".to_string())?;
        *slot = Some(Box::new(tick_fn));
    }

    let mut name_w = to_wide(Constants::APP_NAME);
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: name_w.as_mut_ptr(),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];

    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 {
        let err = last_win32_error();
        if let Ok(mut slot) = SERVICE_TICK_FN.lock() {
            *slot = None;
        }
        return Err(format!("StartServiceCtrlDispatcherW failed: {err}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_name_normalization_and_exclusions() {
        assert_eq!(normalize_process_name("Notepad.EXE"), "notepad");
        assert_eq!(normalize_process_name("  svchost.exe \0\0"), "svchost");
        assert_eq!(normalize_process_name("explorer"), "explorer");
        assert_eq!(normalize_process_name("My App.Exe"), "my app");

        let mut exclusions = BTreeSet::new();
        exclusions.insert("notepad".to_string());
        exclusions.insert("Code.exe".to_string());
        exclusions.insert("myapp".to_string());
        assert!(is_process_excluded("Notepad.exe", &exclusions));
        assert!(is_process_excluded("code", &exclusions));
        assert!(is_process_excluded("My App.exe", &exclusions));
        assert!(!is_process_excluded("explorer.exe", &exclusions));
    }

    #[test]
    fn drive_mask_and_path_formatting() {
        assert_eq!(drive_letters_from_mask(0b0000_0101), vec!['A', 'C']);
        assert_eq!(drive_letters_from_mask(0), Vec::<char>::new());
        assert_eq!(format_drive_root('c'), "C:\\");
        assert_eq!(format_volume_path('d'), r"\\.\D:");
    }

    #[test]
    fn os_version_feature_gates_and_optimize_empty_areas() {
        let xp = OsVersion::from_version(5, 1, 2600, false);
        assert!(xp.has_working_set);
        assert!(xp.has_system_file_cache);
        assert!(xp.has_modified_file_cache);
        assert!(!xp.has_standby_list);
        assert!(!xp.has_combined_page_list);
        assert!(!xp.has_registry_hive);

        let win7 = OsVersion::from_version(6, 1, 7601, true);
        assert!(win7.has_standby_list);
        assert!(win7.has_modified_page_list);
        assert!(!win7.has_combined_page_list);
        assert!(!win7.has_registry_hive);

        let win11 = OsVersion::from_version(10, 0, 22631, true);
        assert!(win11.has_combined_page_list);
        assert!(win11.has_registry_hive);

        let mut steps = Vec::new();
        let res = optimize(
            OptimizationReason::Manual,
            MemoryArea::NONE,
            &BTreeSet::new(),
            &win11,
            |idx, name| steps.push((idx, name.to_string())),
        );
        assert!(steps.is_empty());
        assert!(res.succeeded.is_empty());
        assert!(res.failed.is_empty());
        assert_eq!(res.physical_freed_bytes, 0);

        // Unsupported OS areas fail cleanly without elevating or calling NtSetSystemInformation.
        let mut unsupported_steps = Vec::new();
        let res_unsupported = optimize(
            OptimizationReason::Schedule,
            MemoryArea::COMBINED_PAGE_LIST | MemoryArea::REGISTRY_CACHE,
            &BTreeSet::new(),
            &win7,
            |idx, name| unsupported_steps.push((idx, name.to_string())),
        );
        assert_eq!(
            unsupported_steps,
            vec![
                (1, "CombinedPageList".to_string()),
                (2, "RegistryCache".to_string()),
                (3, "GarbageCollector".to_string()),
            ]
        );
        assert!(res_unsupported.succeeded.is_empty());
        assert_eq!(res_unsupported.failed.len(), 2);
        assert!(res_unsupported.failed[0].error.is_some());
        assert!(res_unsupported.failed[1].error.is_some());
    }

    #[test]
    fn memory_stats_and_live_queries() {
        let mem = get_memory_info().expect("GlobalMemoryStatusEx should succeed");
        assert!(mem.physical.total.bytes > 0);
        assert!(mem.physical.used.percentage <= 100);
        assert_eq!(
            mem.physical.used.percentage + mem.physical.free.percentage,
            100
        );

        let os = get_os_version();
        assert!(os.major >= 6);
        assert!(os.is_windows_vista_or_greater);

        let procs = list_running_processes();
        assert!(!procs.is_empty());
        let mut sorted = procs.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(procs, sorted);
        assert!(
            procs
                .iter()
                .all(|p| !p.ends_with(".exe") && *p == p.to_lowercase())
        );
    }

    #[test]
    fn sid_formatting_and_startup_xml_escaping() {
        let local_system = [1u8, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
        assert_eq!(format_sid_bytes(&local_system).as_deref(), Some("S-1-5-18"));
        // S-1-5-21-100-200
        let mut user_sid = vec![1u8, 3, 0, 0, 0, 0, 0, 5];
        user_sid.extend_from_slice(&21u32.to_le_bytes());
        user_sid.extend_from_slice(&100u32.to_le_bytes());
        user_sid.extend_from_slice(&200u32.to_le_bytes());
        assert_eq!(
            format_sid_bytes(&user_sid).as_deref(),
            Some("S-1-5-21-100-200")
        );
        assert_eq!(format_sid_bytes(&[1u8, 2, 0, 0, 0, 0, 0, 5]), None);
        assert!(
            current_user_sid()
                .as_deref()
                .is_some_and(|s| s.starts_with("S-1-"))
        );

        let xml = build_startup_task_xml(
            "App & <Test>",
            Path::new(r"C:\Program Files\Test\WinMemoryCleaner.exe"),
            "S-1-5-18",
            "Author <1>",
            "2026-01-01T00:00:00",
        );
        assert!(xml.contains("Runs App &amp; &lt;Test&gt; at logon."));
        assert!(xml.contains("<UserId>S-1-5-18</UserId>"));
        assert!(xml.contains(r"&quot;C:\Program Files\Test\WinMemoryCleaner.exe&quot;"));
    }

    #[test]
    fn single_instance_mutex_and_temp_shortcut_roundtrip() {
        let mutex_id = format!("Local\\WmcTestMutex_{}", unsafe { GetCurrentProcessId() });
        let first = acquire_single_instance_mutex(&mutex_id).expect("create mutex");
        assert!(first.is_some());
        let second = acquire_single_instance_mutex(&mutex_id).expect("check existing mutex");
        assert!(second.is_none());
        drop(first);
        let third = acquire_single_instance_mutex(&mutex_id).expect("reacquire mutex");
        assert!(third.is_some());

        let tmp_lnk = std::env::temp_dir().join(format!("wmc_test_shortcut_{}.lnk", unsafe {
            GetCurrentProcessId()
        }));
        let exe = std::env::current_exe().expect("current_exe");
        create_shortcut_at(&tmp_lnk, "WMC Test", &exe).expect("COM IShellLinkW shortcut");
        let bytes = std::fs::read(&tmp_lnk).expect("read shortcut");
        let _ = std::fs::remove_file(&tmp_lnk);
        // Shell Link (.lnk) files start with 4-byte HeaderSize = 0x0000004C.
        assert!(bytes.len() > 76);
        assert_eq!(&bytes[..4], &[0x4C, 0x00, 0x00, 0x00]);
    }
}
