use std::fmt;
use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Not};

/// Application and Windows native constants matching the upstream C# tool.
pub struct Constants;

impl Constants {
    pub const APP_NAME: &'static str = "WinMemoryCleaner";
    pub const APP_TITLE: &'static str = "Windows Memory Cleaner";
    pub const APP_ID: &'static str = "C7F29A45-8B3E-4D2F-9A1C-5E7B2D4F8C6A";
    pub const APP_SHORTCUT: &'static str = "Windows Memory Cleaner.lnk";
    pub const APP_LICENSE: &'static str = "GPL-3.0";
    pub const APP_AUTHOR: &'static str = "Igor Mundstein";
    pub const APP_VERSION: &'static str = env!("CARGO_PKG_VERSION");

    pub const AUTO_OPTIMIZATION_MEMORY_USAGE_INTERVAL_MINS: u32 = 5;
    pub const AUTO_UPDATE_INTERVAL_HOURS: u64 = 24;

    pub const REGISTRY_KEY_SETTINGS: &'static str = r"SOFTWARE\WinMemoryCleaner";
    pub const REGISTRY_KEY_EXCLUSION_LIST: &'static str =
        r"SOFTWARE\WinMemoryCleaner\ProcessExclusionList";

    pub const REPO_URL: &'static str = "https://github.com/furkan5665st/winmemorycleaner-rs";
    pub const REPO_API_LATEST_RELEASE: &'static str =
        "https://api.github.com/repos/furkan5665st/winmemorycleaner-rs/releases/latest";
    pub const ABOUT_URL: &'static str =
        "https://github.com/furkan5665st/winmemorycleaner-rs#windows-memory-cleaner";
    pub const UPSTREAM_URL: &'static str = "https://github.com/IgorMundstein/WinMemoryCleaner";

    pub const DONATION_BTC_URI: &'static str = "https://www.blockchain.com/explorer/addresses/btc/bc1qu884q5r2uqugvdhyk8l6waakumeve7jykqp7ap";
    pub const DONATION_ETH_URI: &'static str = "https://www.blockchain.com/explorer/addresses/eth/0xb71A94733B0578D155D9A765E0d2C4dA0f44156d";
    pub const DONATION_GITHUB_SPONSOR_URI: &'static str =
        "https://github.com/sponsors/IgorMundstein";
    pub const DONATION_KOFI_URI: &'static str = "https://ko-fi.com/igormundstein";

    pub const SE_DEBUG_NAME: &'static str = "SeDebugPrivilege";
    pub const SE_INCREASE_QUOTA_NAME: &'static str = "SeIncreaseQuotaPrivilege";
    pub const SE_PROF_SINGLE_PROCESS_NAME: &'static str = "SeProfileSingleProcessPrivilege";

    pub const SYS_COMBINE_PHYSICAL_MEMORY_INFO: i32 = 130;
    pub const SYS_FILE_CACHE_INFO: i32 = 21;
    pub const SYS_MEMORY_LIST_INFO: i32 = 80;
    pub const SYS_REGISTRY_RECONCILIATION_INFO: i32 = 155;

    pub const MEM_LIST_EMPTY_WORKING_SETS: i32 = 2;
    pub const MEM_LIST_FLUSH_MODIFIED_LIST: i32 = 3;
    pub const MEM_LIST_PURGE_STANDBY_LIST: i32 = 4;
    pub const MEM_LIST_PURGE_LOW_PRIORITY_STANDBY_LIST: i32 = 5;

    pub const FSCTL_DISCARD_VOLUME_CACHE: u32 = 589828;
    pub const FSCTL_RESET_WRITE_ORDER: u32 = 589832;

    pub const MOD_ALT: u32 = 0x0001;
    pub const MOD_CONTROL: u32 = 0x0002;
    pub const MOD_SHIFT: u32 = 0x0004;
    pub const MOD_WIN: u32 = 0x0008;
    pub const MOD_NOREPEAT: u32 = 0x4000;
}

/// Bitmask of Windows memory areas eligible for optimization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MemoryArea(u32);

impl MemoryArea {
    pub const NONE: Self = Self(0);
    pub const COMBINED_PAGE_LIST: Self = Self(1);
    pub const MODIFIED_FILE_CACHE: Self = Self(2);
    pub const MODIFIED_PAGE_LIST: Self = Self(4);
    pub const REGISTRY_CACHE: Self = Self(8);
    pub const STANDBY_LIST: Self = Self(16);
    pub const STANDBY_LIST_LOW_PRIORITY: Self = Self(32);
    pub const SYSTEM_FILE_CACHE: Self = Self(64);
    pub const WORKING_SET: Self = Self(128);
    pub const ALL_VALID_MASK: u32 = 0xFF;

    /// Upstream default enables all areas except `STANDBY_LIST_LOW_PRIORITY` (mutually exclusive with `STANDBY_LIST`).
    pub const DEFAULT: Self = Self(1 | 2 | 4 | 8 | 16 | 64 | 128);

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn from_bits_truncate(bits: u32) -> Self {
        Self(bits & Self::ALL_VALID_MASK)
    }

    pub const fn from_bits(bits: u32) -> Option<Self> {
        if bits & !Self::ALL_VALID_MASK == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0 && other.0 != 0
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub fn remove(&mut self, other: Self) {
        self.0 &= !other.0;
    }

    /// Toggles `other` while enforcing mutual exclusion between `STANDBY_LIST` and `STANDBY_LIST_LOW_PRIORITY`.
    pub fn toggle(&mut self, other: Self) {
        if self.contains(other) {
            self.remove(other);
        } else {
            self.insert(other);
            if other == Self::STANDBY_LIST {
                self.remove(Self::STANDBY_LIST_LOW_PRIORITY);
            } else if other == Self::STANDBY_LIST_LOW_PRIORITY {
                self.remove(Self::STANDBY_LIST);
            }
        }
    }

    /// Ensures `STANDBY_LIST` and `STANDBY_LIST_LOW_PRIORITY` are never active together.
    pub const fn normalize_standby(self) -> Self {
        if (self.0 & Self::STANDBY_LIST.0) != 0 && (self.0 & Self::STANDBY_LIST_LOW_PRIORITY.0) != 0
        {
            Self(self.0 & !Self::STANDBY_LIST_LOW_PRIORITY.0)
        } else {
            self
        }
    }

    pub const fn count_areas(self) -> u8 {
        (self.0 & Self::ALL_VALID_MASK).count_ones() as u8
    }
}

impl Default for MemoryArea {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl BitOr for MemoryArea {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for MemoryArea {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for MemoryArea {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for MemoryArea {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl Not for MemoryArea {
    type Output = Self;
    fn not(self) -> Self {
        Self(!self.0 & Self::ALL_VALID_MASK)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OptimizationReason {
    LowMemory,
    Manual,
    Schedule,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[repr(u32)]
pub enum Priority {
    #[default]
    Low = 0,
    Normal = 1,
    High = 2,
}

impl Priority {
    pub const fn from_u32(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Low),
            1 => Some(Self::Normal),
            2 => Some(Self::High),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum ThemeKind {
    #[default]
    Dark,
    Light,
}

impl ThemeKind {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum MemoryUnit {
    B = 0,
    KB = 1,
    MB = 2,
    GB = 3,
    TB = 4,
    PB = 5,
    EB = 6,
    ZB = 7,
    YB = 8,
}

impl MemoryUnit {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::B => "B",
            Self::KB => "KB",
            Self::MB => "MB",
            Self::GB => "GB",
            Self::TB => "TB",
            Self::PB => "PB",
            Self::EB => "EB",
            Self::ZB => "ZB",
            Self::YB => "YB",
        }
    }
}

impl fmt::Display for MemoryUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Converts a byte count into `(scaled_value, unit)` using binary 1024-byte steps.
pub fn to_memory_unit(bytes: u64) -> (f64, MemoryUnit) {
    if bytes < 1024 {
        return (bytes as f64, MemoryUnit::B);
    }

    let mag = (bytes.ilog2() / 10).min(8);
    let unit = match mag {
        1 => MemoryUnit::KB,
        2 => MemoryUnit::MB,
        3 => MemoryUnit::GB,
        4 => MemoryUnit::TB,
        5 => MemoryUnit::PB,
        6 => MemoryUnit::EB,
        7 => MemoryUnit::ZB,
        _ => MemoryUnit::YB,
    };
    let divisor = 1024_f64.powi(mag as i32);
    (bytes as f64 / divisor, unit)
}

/// Formats a float to at most one decimal place without trailing `.0`, matching C# `{0:0.#}`.
pub fn format_decimal_1(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if (rounded.fract()).abs() < f64::EPSILON {
        format!("{:.0}", rounded)
    } else {
        format!("{:.1}", rounded)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemorySize {
    pub bytes: u64,
    pub value: f64,
    pub unit: MemoryUnit,
    pub percentage: u8,
}

impl MemorySize {
    pub fn new(bytes: u64, percentage: u8) -> Self {
        let (value, unit) = to_memory_unit(bytes);
        Self {
            bytes,
            value,
            unit,
            percentage: percentage.min(100),
        }
    }
}

impl Default for MemorySize {
    fn default() -> Self {
        Self::new(0, 0)
    }
}

impl fmt::Display for MemorySize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} ({}%)",
            format_decimal_1(self.value),
            self.unit,
            self.percentage
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct MemoryStats {
    pub free: MemorySize,
    pub total: MemorySize,
    pub used: MemorySize,
}

impl MemoryStats {
    pub fn new(free: u64, total: u64, used_pct: Option<u8>) -> Self {
        let used_bytes = total.abs_diff(free);
        let used_percent = match used_pct {
            Some(p) => p.min(100),
            None if total > 0 && used_bytes > 0 => ((used_bytes as f64 * 100.0) / total as f64)
                .floor()
                .clamp(0.0, 100.0) as u8,
            None => 0,
        };
        let free_percent = 100_u8.saturating_sub(used_percent);

        Self {
            free: MemorySize::new(free, free_percent),
            total: MemorySize::new(total, 100),
            used: MemorySize::new(used_bytes, used_percent),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct MemoryInfo {
    pub physical: MemoryStats,
    pub virtual_mem: MemoryStats,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct OsVersion {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
    pub is_64_bit: bool,
    pub is_windows_xp_or_greater: bool,
    pub is_windows_vista_or_greater: bool,
    pub is_windows_7_or_greater: bool,
    pub is_windows_8_or_greater: bool,
    pub is_windows_81_or_greater: bool,
    pub is_windows_10_or_greater: bool,
    pub has_combined_page_list: bool,
    pub has_hotkey_manager: bool,
    pub has_modified_file_cache: bool,
    pub has_modified_page_list: bool,
    pub has_registry_hive: bool,
    pub has_standby_list: bool,
    pub has_system_file_cache: bool,
    pub has_working_set: bool,
}

impl OsVersion {
    pub const fn from_version(major: u32, minor: u32, build: u32, is_64_bit: bool) -> Self {
        let is_xp = major > 5 || (major == 5 && minor >= 1);
        let is_vista = major >= 6;
        let is_win7 = major > 6 || (major == 6 && minor >= 1);
        let is_win8 = major > 6 || (major == 6 && minor >= 2);
        let is_win81 = major > 6 || (major == 6 && minor >= 3);
        let is_win10 = major >= 10;

        Self {
            major,
            minor,
            build,
            is_64_bit,
            is_windows_xp_or_greater: is_xp,
            is_windows_vista_or_greater: is_vista,
            is_windows_7_or_greater: is_win7,
            is_windows_8_or_greater: is_win8,
            is_windows_81_or_greater: is_win81,
            is_windows_10_or_greater: is_win10,
            has_combined_page_list: is_win8,
            has_hotkey_manager: is_vista,
            has_modified_file_cache: is_xp,
            has_modified_page_list: is_vista,
            has_registry_hive: is_win81,
            has_standby_list: is_vista,
            has_system_file_cache: is_xp,
            has_working_set: is_xp,
        }
    }

    /// Strips areas unsupported by the detected Windows version.
    pub fn clamp_areas(&self, mut areas: MemoryArea) -> MemoryArea {
        if !self.has_combined_page_list {
            areas.remove(MemoryArea::COMBINED_PAGE_LIST);
        }
        if !self.has_modified_file_cache {
            areas.remove(MemoryArea::MODIFIED_FILE_CACHE);
        }
        if !self.has_modified_page_list {
            areas.remove(MemoryArea::MODIFIED_PAGE_LIST);
        }
        if !self.has_registry_hive {
            areas.remove(MemoryArea::REGISTRY_CACHE);
        }
        if !self.has_standby_list {
            areas.remove(MemoryArea::STANDBY_LIST);
            areas.remove(MemoryArea::STANDBY_LIST_LOW_PRIORITY);
        }
        if !self.has_system_file_cache {
            areas.remove(MemoryArea::SYSTEM_FILE_CACHE);
        }
        if !self.has_working_set {
            areas.remove(MemoryArea::WORKING_SET);
        }
        areas.normalize_standby()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptimizationProgress {
    pub step_index: u8,
    pub total_steps: u8,
    pub step_name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AreaResult {
    pub area: MemoryArea,
    pub name: String,
    pub duration_secs: f64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptimizationResult {
    pub reason: OptimizationReason,
    pub duration_secs: f64,
    pub succeeded: Vec<AreaResult>,
    pub failed: Vec<AreaResult>,
    pub physical_freed_bytes: u64,
    pub virtual_freed_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LogLevel {
    Debug,
    Information,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum NotificationLevel {
    #[default]
    None,
    Information,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    #[allow(clippy::self_named_constructors)]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn to_hex(self, include_alpha: bool) -> String {
        to_hex_code(
            self.r,
            self.g,
            self.b,
            if include_alpha { Some(self.a) } else { None },
        )
    }

    /// Parses `#RGB`, `#RRGGBB`, or `#AARRGGBB` hex colors.
    pub fn from_hex(input: &str) -> Option<Self> {
        let hex = input.trim().strip_prefix('#')?;
        match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                Some(Self::rgb(r, g, b))
            }
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some(Self::rgb(r, g, b))
            }
            8 => {
                let a = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let r = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let g = u8::from_str_radix(&hex[4..6], 16).ok()?;
                let b = u8::from_str_radix(&hex[6..8], 16).ok()?;
                Some(Self::rgba(r, g, b, a))
            }
            _ => None,
        }
    }
}

/// Formats RGB or ARGB bytes into uppercase `#RRGGBB` / `#AARRGGBB` matching C# `Helper.ToHexCode`.
pub fn to_hex_code(r: u8, g: u8, b: u8, alpha: Option<u8>) -> String {
    match alpha {
        Some(a) => format!("#{a:02X}{r:02X}{g:02X}{b:02X}"),
        None => format!("#{r:02X}{g:02X}{b:02X}"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrayIconConfig {
    pub show_memory_usage: bool,
    pub use_transparent_background: bool,
    pub optimize_on_middle_click: bool,
    pub background_color: Rgba,
    pub text_color: Rgba,
    pub optimizing_color: Rgba,
    pub warning_color: Rgba,
    pub danger_color: Rgba,
    pub warning_level: u8,
    pub danger_level: u8,
}

impl Default for TrayIconConfig {
    fn default() -> Self {
        Self {
            show_memory_usage: false,
            use_transparent_background: false,
            optimize_on_middle_click: false,
            background_color: Rgba::rgb(0x00, 0x64, 0x00), // DarkGreen
            text_color: Rgba::rgb(0xFF, 0xFF, 0xFF),       // White
            optimizing_color: Rgba::rgb(0x69, 0x69, 0x69), // DimGray
            warning_color: Rgba::rgb(0xB8, 0x86, 0x0B),    // DarkGoldenrod
            danger_color: Rgba::rgb(0x8B, 0x00, 0x00),     // DarkRed
            warning_level: 80,
            danger_level: 90,
        }
    }
}

pub const HOTKEY_MODIFIER_OPTIONS: &[(u32, &str)] = &[
    (Constants::MOD_CONTROL | Constants::MOD_ALT, "CTRL + ALT"),
    (
        Constants::MOD_CONTROL | Constants::MOD_SHIFT,
        "CTRL + SHIFT",
    ),
    (Constants::MOD_ALT | Constants::MOD_SHIFT, "SHIFT + ALT"),
];

pub const HOTKEY_KEY_OPTIONS: &[(u32, &str)] = &[
    (0x41, "A"),
    (0x42, "B"),
    (0x43, "C"),
    (0x44, "D"),
    (0x45, "E"),
    (0x46, "F"),
    (0x47, "G"),
    (0x48, "H"),
    (0x49, "I"),
    (0x4A, "J"),
    (0x4B, "K"),
    (0x4C, "L"),
    (0x4D, "M"),
    (0x4E, "N"),
    (0x4F, "O"),
    (0x50, "P"),
    (0x51, "Q"),
    (0x52, "R"),
    (0x53, "S"),
    (0x54, "T"),
    (0x55, "U"),
    (0x56, "V"),
    (0x57, "W"),
    (0x58, "X"),
    (0x59, "Y"),
    (0x5A, "Z"),
    (0x70, "F1"),
    (0x71, "F2"),
    (0x72, "F3"),
    (0x73, "F4"),
    (0x74, "F5"),
    (0x75, "F6"),
    (0x76, "F7"),
    (0x77, "F8"),
    (0x78, "F9"),
    (0x79, "F10"),
    (0x7A, "F11"),
    (0x7B, "F12"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HotkeyConfig {
    pub enabled: bool,
    pub modifiers: u32,
    pub vk: u32,
}

impl HotkeyConfig {
    pub const fn new(enabled: bool, modifiers: u32, vk: u32) -> Self {
        Self {
            enabled,
            modifiers,
            vk,
        }
    }

    pub fn vk_name(vk: u32) -> &'static str {
        HOTKEY_KEY_OPTIONS
            .iter()
            .find(|(code, _)| *code == vk)
            .map(|(_, label)| *label)
            .unwrap_or("M")
    }

    pub fn modifiers_name(modifiers: u32) -> String {
        let mut parts = Vec::new();
        if (modifiers & Constants::MOD_WIN) != 0 {
            parts.push("WIN");
        }
        if (modifiers & Constants::MOD_SHIFT) != 0 {
            parts.push("SHIFT");
        }
        if (modifiers & Constants::MOD_CONTROL) != 0 {
            parts.push("CTRL");
        }
        if (modifiers & Constants::MOD_ALT) != 0 {
            parts.push("ALT");
        }
        if parts.is_empty() {
            "NONE".to_string()
        } else {
            parts.join(" + ")
        }
    }

    pub fn format_display(&self) -> String {
        format!(
            "{} + {}",
            Self::modifiers_name(self.modifiers),
            Self::vk_name(self.vk)
        )
    }

    /// Maps Win32 VK (`0x41..=0x5A`, `0x70..=0x7B`) to WPF `System.Windows.Input.Key` (`44..=69`, `90..=101`)
    /// so HKLM registry entries stay interoperable with the C# version.
    pub const fn vk_to_wpf_key(vk: u32) -> u32 {
        match vk {
            0x41..=0x5A => 44 + (vk - 0x41),
            0x70..=0x7B => 90 + (vk - 0x70),
            _ => 56, // Key.M
        }
    }

    /// Maps WPF `System.Windows.Input.Key` (`44..=69`, `90..=101`) back to Win32 VK.
    pub const fn wpf_key_to_vk(wpf_key: u32) -> Option<u32> {
        match wpf_key {
            44..=69 => Some(0x41 + (wpf_key - 44)),
            90..=101 => Some(0x70 + (wpf_key - 90)),
            _ => None,
        }
    }

    pub fn parse_key_name(name: &str) -> Option<u32> {
        let upper = name.trim().to_ascii_uppercase();
        HOTKEY_KEY_OPTIONS
            .iter()
            .find(|(_, label)| *label == upper)
            .map(|(vk, _)| *vk)
    }
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            modifiers: Constants::MOD_CONTROL | Constants::MOD_SHIFT,
            vk: 0x4D, // 'M'
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_area_flags_and_mutual_exclusion() {
        assert_eq!(MemoryArea::DEFAULT.bits(), 223);
        assert_eq!(MemoryArea::DEFAULT.count_areas(), 7);

        let mut areas = MemoryArea::DEFAULT;
        assert!(areas.contains(MemoryArea::STANDBY_LIST));
        assert!(!areas.contains(MemoryArea::STANDBY_LIST_LOW_PRIORITY));

        areas.toggle(MemoryArea::STANDBY_LIST_LOW_PRIORITY);
        assert!(!areas.contains(MemoryArea::STANDBY_LIST));
        assert!(areas.contains(MemoryArea::STANDBY_LIST_LOW_PRIORITY));

        areas.toggle(MemoryArea::STANDBY_LIST);
        assert!(areas.contains(MemoryArea::STANDBY_LIST));
        assert!(!areas.contains(MemoryArea::STANDBY_LIST_LOW_PRIORITY));

        let both =
            (MemoryArea::STANDBY_LIST | MemoryArea::STANDBY_LIST_LOW_PRIORITY).normalize_standby();
        assert_eq!(both, MemoryArea::STANDBY_LIST);
        assert_eq!(MemoryArea::from_bits(0x100), None);
    }

    #[test]
    fn memory_unit_and_stats_math() {
        assert_eq!(to_memory_unit(0), (0.0, MemoryUnit::B));
        assert_eq!(to_memory_unit(512), (512.0, MemoryUnit::B));
        assert_eq!(to_memory_unit(2048), (2.0, MemoryUnit::KB));
        assert_eq!(to_memory_unit(1024 * 1024), (1.0, MemoryUnit::MB));
        assert_eq!(to_memory_unit(1024 * 1024 * 1024), (1.0, MemoryUnit::GB));

        let stats = MemoryStats::new(4 * 1024_u64.pow(3), 8 * 1024_u64.pow(3), Some(50));
        assert_eq!(stats.used.percentage, 50);
        assert_eq!(stats.free.percentage, 50);
        assert_eq!(stats.used.to_string(), "4 GB (50%)");

        let auto_stats = MemoryStats::new(2 * 1024_u64.pow(3), 8 * 1024_u64.pow(3), None);
        assert_eq!(auto_stats.used.percentage, 75);
        assert_eq!(auto_stats.free.percentage, 25);
    }

    #[test]
    fn os_version_capabilities() {
        let xp = OsVersion::from_version(5, 1, 2600, false);
        assert!(xp.has_working_set);
        assert!(!xp.has_standby_list);
        assert!(!xp.has_combined_page_list);
        assert!(!xp.has_registry_hive);

        let win7 = OsVersion::from_version(6, 1, 7601, true);
        assert!(win7.has_standby_list);
        assert!(!win7.has_combined_page_list);
        assert!(!win7.has_registry_hive);

        let win10 = OsVersion::from_version(10, 0, 19045, true);
        assert!(win10.has_combined_page_list);
        assert!(win10.has_registry_hive);
        assert!(win10.has_hotkey_manager);
    }

    #[test]
    fn hex_and_hotkey_conversions() {
        assert_eq!(to_hex_code(255, 128, 64, None), "#FF8040");
        assert_eq!(to_hex_code(255, 128, 64, Some(200)), "#C8FF8040");
        assert_eq!(
            Rgba::from_hex("#C8FF8040"),
            Some(Rgba::rgba(255, 128, 64, 200))
        );
        assert_eq!(Rgba::from_hex("#F80"), Some(Rgba::rgb(255, 136, 0)));
        assert_eq!(Rgba::from_hex("invalid"), None);

        assert_eq!(HotkeyConfig::vk_to_wpf_key(0x4D), 56);
        assert_eq!(HotkeyConfig::wpf_key_to_vk(56), Some(0x4D));
        assert_eq!(HotkeyConfig::vk_to_wpf_key(0x70), 90);
        assert_eq!(HotkeyConfig::wpf_key_to_vk(90), Some(0x70));
        assert_eq!(HotkeyConfig::parse_key_name("f12"), Some(0x7B));
        assert_eq!(HotkeyConfig::default().format_display(), "SHIFT + CTRL + M");
    }
}
