use std::collections::BTreeSet;
use std::io;
use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, REG_QWORD, REG_SZ};

use crate::i18n_theme::match_language_code;
use crate::types::{Constants, HotkeyConfig, MemoryArea, Priority, Rgba, TrayIconConfig};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub always_on_top: bool,
    pub auto_optimization_interval: i32,
    pub auto_optimization_memory_usage: i32,
    pub auto_update: bool,
    pub close_after_optimization: bool,
    pub close_to_the_notification_area: bool,
    pub compact_mode: bool,
    pub create_start_menu_shortcut: bool,
    pub font_size: f64,
    pub language: String,
    pub memory_areas: MemoryArea,
    pub hotkey: HotkeyConfig,
    pub process_exclusion_list: BTreeSet<String>,
    pub run_on_priority: Priority,
    pub run_on_startup: bool,
    pub show_optimization_notifications: bool,
    pub show_virtual_memory: bool,
    pub start_minimized: bool,
    pub tray_icon: TrayIconConfig,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            always_on_top: false,
            auto_optimization_interval: 0,
            auto_optimization_memory_usage: 0,
            auto_update: true,
            close_after_optimization: false,
            close_to_the_notification_area: false,
            compact_mode: false,
            create_start_menu_shortcut: true,
            font_size: 14.0,
            language: "en".to_string(),
            memory_areas: MemoryArea::DEFAULT,
            hotkey: HotkeyConfig::default(),
            process_exclusion_list: BTreeSet::new(),
            run_on_priority: Priority::Low,
            run_on_startup: false,
            show_optimization_notifications: true,
            show_virtual_memory: false,
            start_minimized: false,
            tray_icon: TrayIconConfig::default(),
        }
    }
}

impl Settings {
    /// Loads settings from `HKLM\SOFTWARE\WinMemoryCleaner` (falling back to defaults + system locale on first run).
    pub fn load() -> Self {
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        Self::load_from_reg(
            &hklm,
            Constants::REGISTRY_KEY_SETTINGS,
            Constants::REGISTRY_KEY_EXCLUSION_LIST,
        )
    }

    /// Saves settings to `HKLM\SOFTWARE\WinMemoryCleaner` and `ProcessExclusionList`.
    pub fn save(&self) -> io::Result<()> {
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        self.save_to_reg(
            &hklm,
            Constants::REGISTRY_KEY_SETTINGS,
            Constants::REGISTRY_KEY_EXCLUSION_LIST,
        )
    }

    /// Resets all settings to defaults, optionally keeping the currently selected language.
    pub fn reset(&mut self, keep_language: bool) {
        let prev_lang = self.language.clone();
        *self = Self::default();
        if keep_language && !prev_lang.trim().is_empty() {
            self.language = prev_lang;
        }
    }

    pub fn add_excluded_process(&mut self, name: &str) -> bool {
        let normalized = normalize_process_name(name);
        if normalized.is_empty() {
            return false;
        }
        self.process_exclusion_list.insert(normalized)
    }

    pub fn remove_excluded_process(&mut self, name: &str) -> bool {
        let normalized = normalize_process_name(name);
        if self.process_exclusion_list.remove(&normalized) {
            return true;
        }
        if let Some(existing) = self
            .process_exclusion_list
            .iter()
            .find(|p| p.eq_ignore_ascii_case(name.trim()))
            .cloned()
        {
            return self.process_exclusion_list.remove(&existing);
        }
        false
    }

    pub fn load_from_reg(root: &RegKey, settings_path: &str, exclusion_path: &str) -> Self {
        let mut s = Self::default();

        if let Ok(excl_key) = root.open_subkey_with_flags(exclusion_path, KEY_READ) {
            for (name, _) in excl_key.enum_values().flatten() {
                let norm = normalize_process_name(&name);
                if !norm.is_empty() {
                    s.process_exclusion_list.insert(norm);
                }
            }
        }

        if let Ok(key) = root.open_subkey_with_flags(settings_path, KEY_READ) {
            s.always_on_top = read_bool(&key, "AlwaysOnTop", s.always_on_top);
            s.auto_optimization_interval = read_i32(
                &key,
                "AutoOptimizationInterval",
                s.auto_optimization_interval,
            )
            .clamp(0, 168);
            s.auto_optimization_memory_usage = read_i32(
                &key,
                "AutoOptimizationMemoryUsage",
                s.auto_optimization_memory_usage,
            )
            .clamp(0, 100);
            s.auto_update = read_bool(&key, "AutoUpdate", s.auto_update);
            s.close_after_optimization =
                read_bool(&key, "CloseAfterOptimization", s.close_after_optimization);
            s.close_to_the_notification_area = read_bool(
                &key,
                "CloseToTheNotificationArea",
                s.close_to_the_notification_area,
            );
            s.compact_mode = read_bool(&key, "CompactMode", s.compact_mode);
            s.create_start_menu_shortcut = read_bool(
                &key,
                "CreateStartMenuShortcut",
                s.create_start_menu_shortcut,
            );
            s.font_size = read_f64(&key, "FontSize", s.font_size).clamp(12.0, 18.0);
            if let Some(lang) = read_string(&key, "Language")
                && !lang.trim().is_empty()
            {
                s.language = match_language_code(&lang).to_string();
            }

            if let Some(areas) = read_memory_areas(&key, "MemoryAreas") {
                s.memory_areas = areas.normalize_standby();
            }

            if let Some(vk) = read_hotkey_vk(&key, "OptimizationKey") {
                s.hotkey.vk = vk;
            }
            if let Some(mods) = read_hotkey_modifiers(&key, "OptimizationModifiers") {
                s.hotkey.modifiers = mods;
            }
            s.hotkey.enabled = read_bool(&key, "UseHotkey", s.hotkey.enabled);

            if let Some(prio) = read_priority(&key, "RunOnPriority") {
                s.run_on_priority = prio;
            }
            s.run_on_startup = read_bool(&key, "RunOnStartup", s.run_on_startup);
            s.show_optimization_notifications = read_bool(
                &key,
                "ShowOptimizationNotifications",
                s.show_optimization_notifications,
            );
            s.show_virtual_memory = read_bool(&key, "ShowVirtualMemory", s.show_virtual_memory);
            s.start_minimized = read_bool(&key, "StartMinimized", s.start_minimized);

            s.tray_icon.background_color = read_color(
                &key,
                "TrayIconBackgroundColor",
                s.tray_icon.background_color,
            );
            s.tray_icon.danger_color =
                read_color(&key, "TrayIconDangerColor", s.tray_icon.danger_color);
            s.tray_icon.danger_level =
                read_i32(&key, "TrayIconDangerLevel", s.tray_icon.danger_level as i32).clamp(1, 99)
                    as u8;
            s.tray_icon.optimize_on_middle_click = read_bool(
                &key,
                "TrayIconOptimizeOnMiddleMouseClick",
                s.tray_icon.optimize_on_middle_click,
            );
            s.tray_icon.optimizing_color = read_color(
                &key,
                "TrayIconOptimizingColor",
                s.tray_icon.optimizing_color,
            );
            s.tray_icon.show_memory_usage = read_bool(
                &key,
                "TrayIconShowMemoryUsage",
                s.tray_icon.show_memory_usage,
            );
            s.tray_icon.text_color = read_color(&key, "TrayIconTextColor", s.tray_icon.text_color);
            s.tray_icon.use_transparent_background = read_bool(
                &key,
                "TrayIconUseTransparentBackground",
                s.tray_icon.use_transparent_background,
            );
            s.tray_icon.warning_color =
                read_color(&key, "TrayIconWarningColor", s.tray_icon.warning_color);
            s.tray_icon.warning_level = read_i32(
                &key,
                "TrayIconWarningLevel",
                s.tray_icon.warning_level as i32,
            )
            .clamp(1, 99) as u8;
        } else {
            s.language = detect_system_language().to_string();
        }

        s
    }

    pub fn save_to_reg(
        &self,
        root: &RegKey,
        settings_path: &str,
        exclusion_path: &str,
    ) -> io::Result<()> {
        let _ = root.delete_subkey(exclusion_path);
        if !self.process_exclusion_list.is_empty() {
            let (excl_key, _) = root.create_subkey(exclusion_path)?;
            for proc_name in &self.process_exclusion_list {
                let norm = normalize_process_name(proc_name);
                if !norm.is_empty() {
                    excl_key.set_value(norm, &"")?;
                }
            }
        }

        let (key, _) = root.create_subkey(settings_path)?;
        key.set_value("AlwaysOnTop", &bool_dword(self.always_on_top))?;
        key.set_value(
            "AutoOptimizationInterval",
            &(self.auto_optimization_interval.max(0) as u32),
        )?;
        key.set_value(
            "AutoOptimizationMemoryUsage",
            &(self.auto_optimization_memory_usage.max(0) as u32),
        )?;
        key.set_value("AutoUpdate", &bool_dword(self.auto_update))?;
        key.set_value(
            "CloseAfterOptimization",
            &bool_dword(self.close_after_optimization),
        )?;
        key.set_value(
            "CloseToTheNotificationArea",
            &bool_dword(self.close_to_the_notification_area),
        )?;
        key.set_value("CompactMode", &bool_dword(self.compact_mode))?;
        key.set_value(
            "CreateStartMenuShortcut",
            &bool_dword(self.create_start_menu_shortcut),
        )?;
        key.set_value("FontSize", &format!("{}", self.font_size))?;
        key.set_value("Language", &self.language)?;
        key.set_value("MemoryAreas", &self.memory_areas.normalize_standby().bits())?;
        key.set_value(
            "OptimizationKey",
            &HotkeyConfig::vk_to_wpf_key(self.hotkey.vk),
        )?;
        key.set_value("OptimizationModifiers", &self.hotkey.modifiers)?;
        key.set_value("RunOnPriority", &(self.run_on_priority as u32))?;
        key.set_value("RunOnStartup", &bool_dword(self.run_on_startup))?;
        key.set_value(
            "ShowOptimizationNotifications",
            &bool_dword(self.show_optimization_notifications),
        )?;
        key.set_value("ShowVirtualMemory", &bool_dword(self.show_virtual_memory))?;
        key.set_value("StartMinimized", &bool_dword(self.start_minimized))?;
        key.set_value(
            "TrayIconBackgroundColor",
            &self.tray_icon.background_color.to_hex(true),
        )?;
        key.set_value(
            "TrayIconDangerColor",
            &self.tray_icon.danger_color.to_hex(true),
        )?;
        key.set_value("TrayIconDangerLevel", &(self.tray_icon.danger_level as u32))?;
        key.set_value(
            "TrayIconOptimizeOnMiddleMouseClick",
            &bool_dword(self.tray_icon.optimize_on_middle_click),
        )?;
        key.set_value(
            "TrayIconOptimizingColor",
            &self.tray_icon.optimizing_color.to_hex(true),
        )?;
        key.set_value(
            "TrayIconShowMemoryUsage",
            &bool_dword(self.tray_icon.show_memory_usage),
        )?;
        key.set_value("TrayIconTextColor", &self.tray_icon.text_color.to_hex(true))?;
        key.set_value(
            "TrayIconUseTransparentBackground",
            &bool_dword(self.tray_icon.use_transparent_background),
        )?;
        key.set_value(
            "TrayIconWarningColor",
            &self.tray_icon.warning_color.to_hex(true),
        )?;
        key.set_value(
            "TrayIconWarningLevel",
            &(self.tray_icon.warning_level as u32),
        )?;
        key.set_value("UseHotkey", &bool_dword(self.hotkey.enabled))?;
        Ok(())
    }
}

pub fn normalize_process_name(name: &str) -> String {
    let no_ws: String = name.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws.to_ascii_lowercase().replace(".exe", "")
}

pub fn detect_system_language() -> &'static str {
    let mut buf = [0u16; 85];
    let len = unsafe {
        windows_sys::Win32::Globalization::GetUserDefaultLocaleName(
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    if len > 1 {
        let tag = String::from_utf16_lossy(&buf[..(len as usize - 1)]);
        return match_language_code(&tag);
    }
    "en"
}

const fn bool_dword(v: bool) -> u32 {
    if v { 1 } else { 0 }
}

fn reg_to_string(key: &RegKey, name: &str) -> Option<String> {
    let val = key.get_raw_value(name).ok()?;
    match val.vtype {
        REG_SZ => {
            if val.bytes.len() < 2 {
                return Some(String::new());
            }
            let u16s: Vec<u16> = val
                .bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
                .collect();
            let trimmed = match u16s.iter().position(|&c| c == 0) {
                Some(end) => &u16s[..end],
                None => &u16s,
            };
            Some(String::from_utf16_lossy(trimmed))
        }
        REG_DWORD if val.bytes.len() >= 4 => {
            let n = u32::from_le_bytes([val.bytes[0], val.bytes[1], val.bytes[2], val.bytes[3]]);
            Some(n.to_string())
        }
        REG_QWORD if val.bytes.len() >= 8 => {
            let n = u64::from_le_bytes([
                val.bytes[0],
                val.bytes[1],
                val.bytes[2],
                val.bytes[3],
                val.bytes[4],
                val.bytes[5],
                val.bytes[6],
                val.bytes[7],
            ]);
            Some(n.to_string())
        }
        _ => None,
    }
}

fn read_string(key: &RegKey, name: &str) -> Option<String> {
    reg_to_string(key, name)
}

fn read_bool(key: &RegKey, name: &str, default: bool) -> bool {
    let Some(s) = reg_to_string(key, name) else {
        return default;
    };
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "true" => true,
        "0" | "false" => false,
        _ => default,
    }
}

fn read_i32(key: &RegKey, name: &str, default: i32) -> i32 {
    reg_to_string(key, name)
        .and_then(|s| s.trim().parse::<i32>().ok())
        .unwrap_or(default)
}

fn read_f64(key: &RegKey, name: &str, default: f64) -> f64 {
    reg_to_string(key, name)
        .and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}

fn read_color(key: &RegKey, name: &str, default: Rgba) -> Rgba {
    reg_to_string(key, name)
        .and_then(|s| Rgba::from_hex(&s))
        .unwrap_or(default)
}

fn read_memory_areas(key: &RegKey, name: &str) -> Option<MemoryArea> {
    let s = reg_to_string(key, name)?;
    if let Ok(bits) = s.trim().parse::<u32>() {
        return MemoryArea::from_bits(bits);
    }
    let mut areas = MemoryArea::NONE;
    for part in s.split(',') {
        let area = match part.trim().to_ascii_lowercase().as_str() {
            "combinedpagelist" => MemoryArea::COMBINED_PAGE_LIST,
            "modifiedfilecache" => MemoryArea::MODIFIED_FILE_CACHE,
            "modifiedpagelist" => MemoryArea::MODIFIED_PAGE_LIST,
            "registrycache" => MemoryArea::REGISTRY_CACHE,
            "standbylist" => MemoryArea::STANDBY_LIST,
            "standbylistlowpriority" => MemoryArea::STANDBY_LIST_LOW_PRIORITY,
            "systemfilecache" => MemoryArea::SYSTEM_FILE_CACHE,
            "workingset" => MemoryArea::WORKING_SET,
            "none" => MemoryArea::NONE,
            _ => return None,
        };
        areas |= area;
    }
    Some(areas)
}

fn read_priority(key: &RegKey, name: &str) -> Option<Priority> {
    let s = reg_to_string(key, name)?;
    if let Ok(n) = s.trim().parse::<u32>() {
        return Priority::from_u32(n);
    }
    match s.trim().to_ascii_lowercase().as_str() {
        "low" => Some(Priority::Low),
        "normal" => Some(Priority::Normal),
        "high" => Some(Priority::High),
        _ => None,
    }
}

fn read_hotkey_vk(key: &RegKey, name: &str) -> Option<u32> {
    let s = reg_to_string(key, name)?;
    if let Ok(wpf) = s.trim().parse::<u32>() {
        return HotkeyConfig::wpf_key_to_vk(wpf);
    }
    HotkeyConfig::parse_key_name(&s)
}

fn read_hotkey_modifiers(key: &RegKey, name: &str) -> Option<u32> {
    let s = reg_to_string(key, name)?;
    if let Ok(bits) = s.trim().parse::<u32>() {
        let valid = Constants::MOD_ALT | Constants::MOD_CONTROL | Constants::MOD_SHIFT;
        return ((bits & valid) != 0 && (bits & !0xF) == 0).then_some(bits & valid);
    }
    let mut mods = 0u32;
    for part in s.split([',', '+']) {
        match part.trim().to_ascii_lowercase().as_str() {
            "alt" => mods |= Constants::MOD_ALT,
            "control" | "ctrl" => mods |= Constants::MOD_CONTROL,
            "shift" => mods |= Constants::MOD_SHIFT,
            _ => return None,
        }
    }
    (mods != 0).then_some(mods)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use winreg::enums::HKEY_CURRENT_USER;

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempRegScope {
        base: String,
    }

    impl TempRegScope {
        fn new() -> Self {
            let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let base = format!(
                r"SOFTWARE\WinMemoryCleanerTest_{}_{}",
                std::process::id(),
                seq
            );
            Self { base }
        }

        fn settings_path(&self) -> &str {
            &self.base
        }

        fn exclusion_path(&self) -> String {
            format!(r"{}\ProcessExclusionList", self.base)
        }
    }

    impl Drop for TempRegScope {
        fn drop(&mut self) {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let _ = hkcu.delete_subkey_all(&self.base);
        }
    }

    #[test]
    fn defaults_and_process_normalization() {
        let d = Settings::default();
        assert_eq!(d.font_size, 14.0);
        assert_eq!(d.language, "en");
        assert_eq!(d.memory_areas, MemoryArea::DEFAULT);
        assert_eq!(d.hotkey.vk, 0x4D);
        assert_eq!(
            d.hotkey.modifiers,
            Constants::MOD_CONTROL | Constants::MOD_SHIFT
        );
        assert_eq!(d.tray_icon.warning_level, 80);
        assert_eq!(d.tray_icon.danger_level, 90);
        assert_eq!(d.tray_icon.background_color, Rgba::rgb(0x00, 0x64, 0x00));

        assert_eq!(normalize_process_name("  Chrome.EXE "), "chrome");
        assert_eq!(normalize_process_name("ms edge.exe"), "msedge");
    }

    #[test]
    fn reset_respects_keep_language() {
        let mut s = Settings {
            always_on_top: true,
            auto_optimization_interval: 12,
            auto_update: false,
            font_size: 17.0,
            language: "tr".to_string(),
            run_on_priority: Priority::High,
            ..Default::default()
        };
        s.add_excluded_process("notepad.exe");

        s.reset(true);
        assert_eq!(s.language, "tr");
        assert!(!s.always_on_top);
        assert_eq!(s.auto_optimization_interval, 0);
        assert!(s.auto_update);
        assert_eq!(s.font_size, 14.0);
        assert!(s.process_exclusion_list.is_empty());

        s.reset(false);
        assert_eq!(s.language, "en");
    }

    #[test]
    fn hkcu_roundtrip_and_exclusion_cleanup() {
        let scope = TempRegScope::new();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);

        let mut s = Settings {
            always_on_top: true,
            auto_optimization_interval: 24,
            auto_optimization_memory_usage: 15,
            auto_update: false,
            close_after_optimization: true,
            close_to_the_notification_area: true,
            compact_mode: true,
            create_start_menu_shortcut: false,
            font_size: 16.5,
            language: "pt-BR".to_string(),
            memory_areas: MemoryArea::WORKING_SET | MemoryArea::STANDBY_LIST_LOW_PRIORITY,
            hotkey: HotkeyConfig::new(true, Constants::MOD_CONTROL | Constants::MOD_ALT, 0x74), // F5
            run_on_priority: Priority::High,
            run_on_startup: true,
            show_optimization_notifications: false,
            show_virtual_memory: true,
            start_minimized: true,
            tray_icon: TrayIconConfig {
                show_memory_usage: true,
                use_transparent_background: true,
                optimize_on_middle_click: true,
                background_color: Rgba::rgb(0x11, 0x22, 0x33),
                text_color: Rgba::rgb(0xAA, 0xBB, 0xCC),
                optimizing_color: Rgba::rgb(0x44, 0x55, 0x66),
                warning_color: Rgba::rgb(0xEE, 0xAA, 0x00),
                danger_color: Rgba::rgb(0xFF, 0x00, 0x00),
                warning_level: 70,
                danger_level: 95,
            },
            ..Default::default()
        };
        s.add_excluded_process("  Firefox.EXE ");
        s.add_excluded_process("code.exe");

        s.save_to_reg(&hkcu, scope.settings_path(), &scope.exclusion_path())
            .unwrap();

        let loaded = Settings::load_from_reg(&hkcu, scope.settings_path(), &scope.exclusion_path());
        assert_eq!(loaded, s);

        // Removing all exclusions deletes the ProcessExclusionList subkey cleanly.
        let mut s2 = loaded;
        assert!(s2.remove_excluded_process("firefox"));
        assert!(s2.remove_excluded_process("code.exe"));
        s2.save_to_reg(&hkcu, scope.settings_path(), &scope.exclusion_path())
            .unwrap();
        let reloaded =
            Settings::load_from_reg(&hkcu, scope.settings_path(), &scope.exclusion_path());
        assert!(reloaded.process_exclusion_list.is_empty());
        assert!(hkcu.open_subkey(scope.exclusion_path()).is_err());
    }

    #[test]
    fn parses_legacy_string_registry_values_and_normalizes_standby() {
        let scope = TempRegScope::new();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu.create_subkey(scope.settings_path()).unwrap();

        key.set_value(
            "MemoryAreas",
            &"StandbyList, StandbyListLowPriority, WorkingSet",
        )
        .unwrap();
        key.set_value("OptimizationKey", &"F12").unwrap();
        key.set_value("OptimizationModifiers", &"Alt, Shift")
            .unwrap();
        key.set_value("RunOnPriority", &"Normal").unwrap();
        key.set_value("FontSize", &"15,5").unwrap();

        let loaded = Settings::load_from_reg(&hkcu, scope.settings_path(), &scope.exclusion_path());
        assert_eq!(
            loaded.memory_areas,
            MemoryArea::STANDBY_LIST | MemoryArea::WORKING_SET
        );
        assert_eq!(loaded.hotkey.vk, 0x7B);
        assert_eq!(
            loaded.hotkey.modifiers,
            Constants::MOD_ALT | Constants::MOD_SHIFT
        );
        assert_eq!(loaded.run_on_priority, Priority::Normal);
        assert_eq!(loaded.font_size, 15.5);
    }
}
