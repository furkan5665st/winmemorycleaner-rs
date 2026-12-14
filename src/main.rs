#![cfg_attr(not(test), windows_subsystem = "windows")]

use std::process::ExitCode;
use std::time::{Duration, Instant};

use win_memory_cleaner::i18n_theme::Localization;
use win_memory_cleaner::settings::Settings;
use win_memory_cleaner::types::{
    Constants, LogLevel, MemoryArea, OptimizationReason, Priority, format_decimal_1, to_memory_unit,
};
use win_memory_cleaner::{gui, memory_win32};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CliAction {
    Gui,
    Help,
    Reset,
    Install,
    Uninstall,
    Service,
    Silent(MemoryArea),
}

fn parse_memory_area_flag(token: &str) -> Option<MemoryArea> {
    match token.to_ascii_lowercase().as_str() {
        "combinedpagelist" => Some(MemoryArea::COMBINED_PAGE_LIST),
        "modifiedfilecache" => Some(MemoryArea::MODIFIED_FILE_CACHE),
        "modifiedpagelist" => Some(MemoryArea::MODIFIED_PAGE_LIST),
        "registrycache" => Some(MemoryArea::REGISTRY_CACHE),
        "standbylist" => Some(MemoryArea::STANDBY_LIST),
        "standbylistlowpriority" => Some(MemoryArea::STANDBY_LIST_LOW_PRIORITY),
        "systemfilecache" => Some(MemoryArea::SYSTEM_FILE_CACHE),
        "workingset" => Some(MemoryArea::WORKING_SET),
        _ => None,
    }
}

fn parse_cli_args<I, S>(args: I) -> Result<CliAction, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut mode: Option<CliAction> = None;
    let mut areas = MemoryArea::NONE;

    for raw in args {
        let trimmed = raw.as_ref().trim();
        if trimmed.is_empty() {
            continue;
        }
        let token = trimmed.trim_start_matches(['/', '-']);
        if token.is_empty() {
            return Err(format!("Invalid argument: {trimmed}"));
        }

        match token.to_ascii_lowercase().as_str() {
            "?" | "h" | "help" => return Ok(CliAction::Help),
            "install" => set_single_mode(&mut mode, CliAction::Install, trimmed)?,
            "uninstall" => set_single_mode(&mut mode, CliAction::Uninstall, trimmed)?,
            "reset" => set_single_mode(&mut mode, CliAction::Reset, trimmed)?,
            "service" => set_single_mode(&mut mode, CliAction::Service, trimmed)?,
            _ => {
                if let Some(area) = parse_memory_area_flag(token) {
                    areas.insert(area);
                } else {
                    return Err(format!("Unknown argument: {trimmed}"));
                }
            }
        }
    }

    match (mode, areas.is_empty()) {
        (Some(_), false) => Err("Cannot combine command mode with memory area flags.".to_string()),
        (Some(action), true) => Ok(action),
        (None, false) => Ok(CliAction::Silent(areas.normalize_standby())),
        (None, true) => Ok(CliAction::Gui),
    }
}

fn set_single_mode(slot: &mut Option<CliAction>, next: CliAction, raw: &str) -> Result<(), String> {
    if let Some(existing) = *slot
        && existing != next
    {
        return Err(format!("Conflicting command argument: {raw}"));
    }
    *slot = Some(next);
    Ok(())
}

fn print_usage() {
    println!(
        "{} v{}\n\
        Usage:\n  \
          WinMemoryCleaner.exe                       Launch GUI (or focus existing instance)\n  \
          WinMemoryCleaner.exe [memory area flags]   Run silent console optimization\n  \
          WinMemoryCleaner.exe /Reset                Kill other instances and reset settings\n  \
          WinMemoryCleaner.exe /Install              Install and start Windows Service\n  \
          WinMemoryCleaner.exe /Uninstall            Stop and remove Windows Service\n  \
          WinMemoryCleaner.exe /Service              Run as Windows Service\n  \
          WinMemoryCleaner.exe /? | -h | --help      Show this help\n\n\
        Memory area flags (/ or - prefixed, case-insensitive):\n  \
          /CombinedPageList\n  \
          /ModifiedFileCache\n  \
          /ModifiedPageList\n  \
          /RegistryCache\n  \
          /StandbyList\n  \
          /StandbyListLowPriority\n  \
          /SystemFileCache\n  \
          /WorkingSet",
        Constants::APP_TITLE,
        Constants::APP_VERSION
    );
}

fn run_silent(areas: MemoryArea) -> ExitCode {
    memory_win32::attach_parent_console();
    let settings = Settings::load();
    let loc = Localization::load(&settings.language);
    let os = memory_win32::get_os_version();
    memory_win32::set_process_priority(settings.run_on_priority);

    let result = memory_win32::optimize(
        OptimizationReason::Manual,
        areas,
        &settings.process_exclusion_list,
        &os,
        |_, _| {},
    );

    let (phys_val, phys_unit) = to_memory_unit(result.physical_freed_bytes);
    let (virt_val, virt_unit) = to_memory_unit(result.virtual_freed_bytes);
    println!(
        "{}: {} {} | {}: {} {} ({:.1}s)",
        loc.physical_memory,
        format_decimal_1(phys_val),
        phys_unit,
        loc.virtual_memory,
        format_decimal_1(virt_val),
        virt_unit,
        result.duration_secs
    );

    if !result.failed.is_empty() {
        for err in &result.failed {
            eprintln!(
                "{}: {}",
                err.name,
                err.error.as_deref().unwrap_or("unknown error")
            );
        }
        if result.succeeded.is_empty() {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

fn run_reset() -> ExitCode {
    memory_win32::attach_parent_console();
    let mut settings = Settings::load();
    let loc = Localization::load(&settings.language);

    memory_win32::kill_other_instances();
    settings.reset(true);
    settings.auto_update = false;

    match settings.save() {
        Ok(()) => {
            memory_win32::log_event(LogLevel::Information, &loc.reset_command);
            ExitCode::SUCCESS
        }
        Err(e) => {
            let msg = loc.format_reset_error(&e.to_string());
            memory_win32::log_event(LogLevel::Error, &msg);
            ExitCode::FAILURE
        }
    }
}

fn run_install() -> ExitCode {
    memory_win32::attach_parent_console();
    let mut settings = Settings::load();
    if settings.auto_optimization_interval == 0 {
        settings.auto_optimization_interval = 24;
    }
    if settings.auto_optimization_memory_usage == 0 {
        settings.auto_optimization_memory_usage = 10;
    }
    settings.memory_areas = MemoryArea::DEFAULT;
    settings.run_on_priority = Priority::Low;
    settings.run_on_startup = false;
    settings.show_optimization_notifications = false;

    if let Err(e) = settings.save() {
        let msg = format!("Failed to save service settings: {e}");
        memory_win32::log_event(LogLevel::Error, &msg);
        return ExitCode::FAILURE;
    }

    match memory_win32::install_service() {
        Ok(()) => {
            memory_win32::log_event(
                LogLevel::Information,
                "Windows Memory Cleaner service installed and started.",
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            memory_win32::log_event(LogLevel::Error, &format!("Service install failed: {e}"));
            ExitCode::FAILURE
        }
    }
}

fn run_uninstall() -> ExitCode {
    memory_win32::attach_parent_console();
    match memory_win32::uninstall_service() {
        Ok(()) => {
            memory_win32::log_event(
                LogLevel::Information,
                "Windows Memory Cleaner service uninstalled.",
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            memory_win32::log_event(LogLevel::Error, &format!("Service uninstall failed: {e}"));
            ExitCode::FAILURE
        }
    }
}

fn run_service() -> ExitCode {
    let mut last_interval = Instant::now();
    let mut last_low_mem = Instant::now();
    let os = memory_win32::get_os_version();

    let res = memory_win32::run_windows_service(move || {
        let settings = Settings::load();
        memory_win32::set_process_priority(settings.run_on_priority);

        let Ok(mem) = memory_win32::get_memory_info() else {
            return;
        };
        let areas = os.clamp_areas(settings.memory_areas);
        if areas.is_empty() {
            return;
        }

        if settings.auto_optimization_interval > 0
            && last_interval.elapsed()
                >= Duration::from_secs(settings.auto_optimization_interval as u64 * 3600)
        {
            memory_win32::optimize(
                OptimizationReason::Schedule,
                areas,
                &settings.process_exclusion_list,
                &os,
                |_, _| {},
            );
            last_interval = Instant::now();
            return;
        }

        if settings.auto_optimization_memory_usage > 0
            && i32::from(mem.physical.free.percentage) < settings.auto_optimization_memory_usage
            && last_low_mem.elapsed()
                >= Duration::from_secs(
                    u64::from(Constants::AUTO_OPTIMIZATION_MEMORY_USAGE_INTERVAL_MINS) * 60,
                )
        {
            memory_win32::optimize(
                OptimizationReason::LowMemory,
                areas,
                &settings.process_exclusion_list,
                &os,
                |_, _| {},
            );
            last_low_mem = Instant::now();
        }
    });

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            memory_win32::log_event(LogLevel::Error, &format!("Windows service error: {e}"));
            ExitCode::FAILURE
        }
    }
}

fn run_gui_mode() -> ExitCode {
    let _instance_guard = match memory_win32::acquire_single_instance_mutex(Constants::APP_ID) {
        Ok(Some(guard)) => guard,
        Ok(None) => {
            memory_win32::activate_existing_instance(Constants::APP_TITLE);
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            memory_win32::log_event(LogLevel::Error, &format!("Mutex error: {e}"));
            return ExitCode::FAILURE;
        }
    };

    let settings = Settings::load();
    let os = memory_win32::get_os_version();
    memory_win32::set_process_priority(settings.run_on_priority);

    if let Ok(exe) = std::env::current_exe() {
        let _ = memory_win32::set_start_menu_shortcut(
            settings.create_start_menu_shortcut,
            Constants::APP_TITLE,
            &exe,
        );
        if settings.run_on_startup {
            let _ = memory_win32::set_run_on_startup(true, Constants::APP_TITLE, &exe);
        }
    }

    match gui::run_gui(settings, os) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            memory_win32::log_event(LogLevel::Error, &e);
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_cli_args(&args) {
        Ok(CliAction::Gui) => run_gui_mode(),
        Ok(CliAction::Help) => {
            memory_win32::attach_parent_console();
            print_usage();
            ExitCode::SUCCESS
        }
        Ok(CliAction::Reset) => run_reset(),
        Ok(CliAction::Install) => run_install(),
        Ok(CliAction::Uninstall) => run_uninstall(),
        Ok(CliAction::Service) => run_service(),
        Ok(CliAction::Silent(areas)) => run_silent(areas),
        Err(err) => {
            memory_win32::attach_parent_console();
            eprintln!("{err}\n");
            print_usage();
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_default_and_help_flags() {
        assert_eq!(parse_cli_args::<[&str; 0], &str>([]), Ok(CliAction::Gui));
        assert_eq!(parse_cli_args(["/?"]), Ok(CliAction::Help));
        assert_eq!(parse_cli_args(["-h"]), Ok(CliAction::Help));
        assert_eq!(parse_cli_args(["--help"]), Ok(CliAction::Help));
        assert_eq!(parse_cli_args(["/HELP"]), Ok(CliAction::Help));
    }

    #[test]
    fn cli_command_modes_case_insensitive_and_prefix_flexible() {
        assert_eq!(parse_cli_args(["/Reset"]), Ok(CliAction::Reset));
        assert_eq!(parse_cli_args(["-reset"]), Ok(CliAction::Reset));
        assert_eq!(parse_cli_args(["/Install"]), Ok(CliAction::Install));
        assert_eq!(parse_cli_args(["--install"]), Ok(CliAction::Install));
        assert_eq!(parse_cli_args(["/Uninstall"]), Ok(CliAction::Uninstall));
        assert_eq!(parse_cli_args(["/Service"]), Ok(CliAction::Service));
    }

    #[test]
    fn cli_memory_area_flags_and_standby_mutual_exclusion() {
        assert_eq!(
            parse_cli_args(["/WorkingSet", "-standbylist", "--modifiedfilecache"]),
            Ok(CliAction::Silent(
                MemoryArea::WORKING_SET
                    | MemoryArea::STANDBY_LIST
                    | MemoryArea::MODIFIED_FILE_CACHE
            ))
        );

        assert_eq!(
            parse_cli_args([
                "/combinedpagelist",
                "/modifiedpagelist",
                "/registrycache",
                "/systemfilecache",
                "/standbylistlowpriority"
            ]),
            Ok(CliAction::Silent(
                MemoryArea::COMBINED_PAGE_LIST
                    | MemoryArea::MODIFIED_PAGE_LIST
                    | MemoryArea::REGISTRY_CACHE
                    | MemoryArea::SYSTEM_FILE_CACHE
                    | MemoryArea::STANDBY_LIST_LOW_PRIORITY
            ))
        );

        // StandbyList wins over StandbyListLowPriority when both are passed.
        assert_eq!(
            parse_cli_args(["/StandbyListLowPriority", "/StandbyList"]),
            Ok(CliAction::Silent(MemoryArea::STANDBY_LIST))
        );
    }

    #[test]
    fn cli_rejects_unknown_and_conflicting_flags() {
        assert!(parse_cli_args(["/NotARealFlag"]).is_err());
        assert!(parse_cli_args(["/Install", "/Uninstall"]).is_err());
        assert!(parse_cli_args(["/Reset", "/WorkingSet"]).is_err());
        assert!(parse_cli_args(["/"]).is_err());
    }
}
