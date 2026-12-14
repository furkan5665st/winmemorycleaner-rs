use serde::Deserialize;

use crate::types::{OptimizationReason, Rgba, ThemeKind};

/// Language metadata matching the upstream C# `Language` model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LanguageInfo {
    pub code: &'static str,
    pub english_name: &'static str,
    pub native_name: &'static str,
    pub display_english_name: &'static str,
    pub display_native_name: &'static str,
    pub display_label: &'static str,
    pub is_rtl: bool,
    embedded_json: &'static str,
}

pub const SUPPORTED_LANGUAGES: &[LanguageInfo] = &[
    LanguageInfo {
        code: "sq",
        english_name: "Albanian",
        native_name: "Shqip",
        display_english_name: "Albanian",
        display_native_name: "Shqip",
        display_label: "Albanian (Shqip)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Albanian.json"),
    },
    LanguageInfo {
        code: "ar",
        english_name: "Arabic",
        native_name: "العربية",
        display_english_name: "Arabic",
        display_native_name: "العربية",
        display_label: "Arabic (العربية)",
        is_rtl: true,
        embedded_json: include_str!("../assets/Localization/Arabic.json"),
    },
    LanguageInfo {
        code: "bg",
        english_name: "Bulgarian",
        native_name: "Български",
        display_english_name: "Bulgarian",
        display_native_name: "Български",
        display_label: "Bulgarian (Български)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Bulgarian.json"),
    },
    LanguageInfo {
        code: "zh-Hans",
        english_name: "Chinese (Simplified)",
        native_name: "中文(简体)",
        display_english_name: "Chinese (S)",
        display_native_name: "中文(简体)",
        display_label: "Chinese (S) (中文(简体))",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Chinese (Simplified).json"),
    },
    LanguageInfo {
        code: "zh-Hant",
        english_name: "Chinese (Traditional)",
        native_name: "中文(繁體)",
        display_english_name: "Chinese (T)",
        display_native_name: "中文(繁體)",
        display_label: "Chinese (T) (中文(繁體))",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Chinese (Traditional).json"),
    },
    LanguageInfo {
        code: "nl",
        english_name: "Dutch",
        native_name: "Nederlands",
        display_english_name: "Dutch",
        display_native_name: "Nederlands",
        display_label: "Dutch (Nederlands)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Dutch.json"),
    },
    LanguageInfo {
        code: "en",
        english_name: "English",
        native_name: "English",
        display_english_name: "English",
        display_native_name: "English",
        display_label: "English",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/English.json"),
    },
    LanguageInfo {
        code: "fr",
        english_name: "French",
        native_name: "Français",
        display_english_name: "French",
        display_native_name: "Français",
        display_label: "French (Français)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/French.json"),
    },
    LanguageInfo {
        code: "de",
        english_name: "German",
        native_name: "Deutsch",
        display_english_name: "German",
        display_native_name: "Deutsch",
        display_label: "German (Deutsch)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/German.json"),
    },
    LanguageInfo {
        code: "el",
        english_name: "Greek",
        native_name: "Ελληνικά",
        display_english_name: "Greek",
        display_native_name: "Ελληνικά",
        display_label: "Greek (Ελληνικά)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Greek.json"),
    },
    LanguageInfo {
        code: "he",
        english_name: "Hebrew",
        native_name: "עברית",
        display_english_name: "Hebrew",
        display_native_name: "עברית",
        display_label: "Hebrew (עברית)",
        is_rtl: true,
        embedded_json: include_str!("../assets/Localization/Hebrew.json"),
    },
    LanguageInfo {
        code: "hu",
        english_name: "Hungarian",
        native_name: "Magyar",
        display_english_name: "Hungarian",
        display_native_name: "Magyar",
        display_label: "Hungarian (Magyar)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Hungarian.json"),
    },
    LanguageInfo {
        code: "id",
        english_name: "Indonesian",
        native_name: "Indonesia",
        display_english_name: "Indonesian",
        display_native_name: "Indonesia",
        display_label: "Indonesian (Indonesia)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Indonesian.json"),
    },
    LanguageInfo {
        code: "ga",
        english_name: "Irish",
        native_name: "Gaeilge",
        display_english_name: "Irish",
        display_native_name: "Gaeilge",
        display_label: "Irish (Gaeilge)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Irish.json"),
    },
    LanguageInfo {
        code: "it",
        english_name: "Italian",
        native_name: "Italiano",
        display_english_name: "Italian",
        display_native_name: "Italiano",
        display_label: "Italian (Italiano)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Italian.json"),
    },
    LanguageInfo {
        code: "ja",
        english_name: "Japanese",
        native_name: "日本語",
        display_english_name: "Japanese",
        display_native_name: "日本語",
        display_label: "Japanese (日本語)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Japanese.json"),
    },
    LanguageInfo {
        code: "ko",
        english_name: "Korean",
        native_name: "한국어",
        display_english_name: "Korean",
        display_native_name: "한국어",
        display_label: "Korean (한국어)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Korean.json"),
    },
    LanguageInfo {
        code: "mk",
        english_name: "Macedonian",
        native_name: "Македонски",
        display_english_name: "Macedonian",
        display_native_name: "Македонски",
        display_label: "Macedonian (Македонски)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Macedonian.json"),
    },
    LanguageInfo {
        code: "no",
        english_name: "Norwegian",
        native_name: "Norsk",
        display_english_name: "Norwegian",
        display_native_name: "Norsk",
        display_label: "Norwegian (Norsk)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Norwegian.json"),
    },
    LanguageInfo {
        code: "fa",
        english_name: "Persian",
        native_name: "فارسی",
        display_english_name: "Persian",
        display_native_name: "فارسی",
        display_label: "Persian (فارسی)",
        is_rtl: true,
        embedded_json: include_str!("../assets/Localization/Persian.json"),
    },
    LanguageInfo {
        code: "pl",
        english_name: "Polish",
        native_name: "Polski",
        display_english_name: "Polish",
        display_native_name: "Polski",
        display_label: "Polish (Polski)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Polish.json"),
    },
    LanguageInfo {
        code: "pt-BR",
        english_name: "Portuguese (Brazil)",
        native_name: "Português (Brasil)",
        display_english_name: "Portuguese",
        display_native_name: "Português (BR)",
        display_label: "Portuguese (Português (BR))",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Portuguese (Brazil).json"),
    },
    LanguageInfo {
        code: "pt-PT",
        english_name: "Portuguese (Portugal)",
        native_name: "Português (Portugal)",
        display_english_name: "Portuguese",
        display_native_name: "Português (PT)",
        display_label: "Portuguese (Português (PT))",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Portuguese (Portugal).json"),
    },
    LanguageInfo {
        code: "ru",
        english_name: "Russian",
        native_name: "Русский",
        display_english_name: "Russian",
        display_native_name: "Русский",
        display_label: "Russian (Русский)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Russian.json"),
    },
    LanguageInfo {
        code: "sr",
        english_name: "Serbian",
        native_name: "Srpski",
        display_english_name: "Serbian",
        display_native_name: "Srpski",
        display_label: "Serbian (Srpski)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Serbian.json"),
    },
    LanguageInfo {
        code: "sl",
        english_name: "Slovenian",
        native_name: "Slovenščina",
        display_english_name: "Slovenian",
        display_native_name: "Slovenščina",
        display_label: "Slovenian (Slovenščina)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Slovenian.json"),
    },
    LanguageInfo {
        code: "es",
        english_name: "Spanish",
        native_name: "Español",
        display_english_name: "Spanish",
        display_native_name: "Español",
        display_label: "Spanish (Español)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Spanish.json"),
    },
    LanguageInfo {
        code: "th",
        english_name: "Thai",
        native_name: "ไทย",
        display_english_name: "Thai",
        display_native_name: "ไทย",
        display_label: "Thai (ไทย)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Thai.json"),
    },
    LanguageInfo {
        code: "tr",
        english_name: "Turkish",
        native_name: "Türkçe",
        display_english_name: "Turkish",
        display_native_name: "Türkçe",
        display_label: "Turkish (Türkçe)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Turkish.json"),
    },
    LanguageInfo {
        code: "uk",
        english_name: "Ukrainian",
        native_name: "Українська",
        display_english_name: "Ukrainian",
        display_native_name: "Українська",
        display_label: "Ukrainian (Українська)",
        is_rtl: false,
        embedded_json: include_str!("../assets/Localization/Ukrainian.json"),
    },
];

/// Capitalizes the first letter and every letter immediately following `.` (skipping whitespace),
/// lowercasing all other letters, matching C# `ExtensionMethods.Capitalize`.
pub fn capitalize(input: &str) -> String {
    capitalize_for_locale(input, "en")
}

pub fn capitalize_for_locale(input: &str, locale_code: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    let is_turkish = locale_code.eq_ignore_ascii_case("tr") || locale_code.starts_with("tr-");
    let mut out = String::with_capacity(input.len());
    let mut cap_next = true;

    for ch in input.chars() {
        if ch == '.' {
            out.push('.');
            cap_next = true;
        } else if cap_next && ch.is_whitespace() {
            out.push(ch);
        } else if cap_next && ch.is_alphabetic() {
            if is_turkish && ch == 'i' {
                out.push('\u{0130}'); // 'İ'
            } else {
                for up in ch.to_uppercase() {
                    out.push(up);
                }
            }
            cap_next = false;
        } else {
            if is_turkish && ch == 'I' {
                out.push('\u{0131}'); // 'ı'
            } else if is_turkish && ch == '\u{0130}' {
                out.push('i');
            } else {
                for low in ch.to_lowercase() {
                    out.push(low);
                }
            }
            cap_next = false;
        }
    }
    out
}

/// Finds a supported language by exact locale code or English name (case-insensitive).
pub fn find_language(code_or_name: &str) -> Option<&'static LanguageInfo> {
    let q = code_or_name.trim();
    SUPPORTED_LANGUAGES
        .iter()
        .find(|l| l.code.eq_ignore_ascii_case(q) || l.english_name.eq_ignore_ascii_case(q))
}

/// Resolves a Windows/BCP-47 locale tag (e.g. `en-US`, `pt-BR`, `zh-CN`, `zh-TW`) to a supported language code.
pub fn match_language_code(locale: &str) -> &'static str {
    let trimmed = locale.trim();
    if let Some(lang) = find_language(trimmed) {
        return lang.code;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("zh-hans")
        || lower.starts_with("zh-cn")
        || lower.starts_with("zh-sg")
        || lower == "zh"
    {
        return "zh-Hans";
    }
    if lower.starts_with("zh-hant")
        || lower.starts_with("zh-tw")
        || lower.starts_with("zh-hk")
        || lower.starts_with("zh-mo")
    {
        return "zh-Hant";
    }
    if lower.starts_with("pt-br") {
        return "pt-BR";
    }
    if lower.starts_with("pt") {
        return "pt-PT";
    }
    if let Some((prefix, _)) = trimmed.split_once(['-', '_'])
        && let Some(lang) = find_language(prefix)
    {
        return lang.code;
    }
    "en"
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct Localization {
    pub about: String,
    pub add: String,
    pub always_on_top: String,
    pub auto_optimization: String,
    pub auto_optimization_interval: String,
    pub auto_update: String,
    pub background: String,
    pub close: String,
    pub close_after_optimization: String,
    pub close_to_the_notification_area: String,
    pub collapse: String,
    pub combined_page_list: String,
    pub create_start_menu_shortcut: String,
    pub danger_level: String,
    pub donate: String,
    pub donation_message: String,
    pub donation_title: String,
    pub error: String,
    pub error_admin_privilege_required: String,
    pub error_can_not_save_log: String,
    pub error_memory_area_optimization_not_supported: String,
    pub error_reset_command: String,
    pub every_hour: String,
    pub exit: String,
    pub expand: String,
    pub free: String,
    pub garbage_collector: String,
    pub help: String,
    pub hotkey_is_in_use_by_operating_system: String,
    pub invalid: String,
    pub low_memory: String,
    pub manual: String,
    pub memory_areas: String,
    pub memory_optimized: String,
    pub memory_usage: String,
    pub minimize: String,
    pub modified_file_cache: String,
    pub modified_page_list: String,
    pub no: String,
    pub optimization_hotkey: String,
    pub optimize: String,
    pub optimize_on_middle_mouse_click: String,
    pub optimizing: String,
    pub physical_memory: String,
    pub process_exclusion_list: String,
    pub reason: String,
    pub registry_cache: String,
    pub remove: String,
    pub reset: String,
    pub reset_command: String,
    pub reset_confirmation: String,
    pub run_on_low_priority: String,
    pub run_on_startup: String,
    pub schedule: String,
    pub seconds: String,
    pub settings: String,
    pub show_memory_usage: String,
    pub show_optimization_notifications: String,
    pub show_virtual_memory: String,
    pub standby_list: String,
    pub standby_list_low_priority: String,
    pub start_minimized: String,
    pub system_file_cache: String,
    pub text: String,
    pub tray_icon: String,
    pub updated_to_version: String,
    pub used: String,
    pub use_transparent_background: String,
    pub virtual_memory: String,
    pub when_free_physical_memory_is_below: String,
    pub warning_level: String,
    pub working_set: String,
    pub yes: String,
}

impl Localization {
    /// Parses localization JSON, validates every field is non-blank, and applies locale capitalization.
    pub fn from_json_str(json: &str, locale_code: &str) -> Result<Self, String> {
        let mut loc: Self = serde_json::from_str(json.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("Invalid localization JSON: {e}"))?;

        let mut missing = Vec::new();
        for (key, field) in loc.fields_mut() {
            if field.trim().is_empty() {
                missing.push(key);
            } else {
                *field = capitalize_for_locale(field, locale_code);
            }
        }
        if !missing.is_empty() {
            return Err(format!(
                "Localization missing values: {}",
                missing.join(", ")
            ));
        }
        Ok(loc)
    }

    pub fn load_embedded(code_or_name: &str) -> Self {
        let lang = find_language(code_or_name)
            .or_else(|| find_language("en"))
            .expect("English localization must exist");
        Self::from_json_str(lang.embedded_json, lang.code)
            .expect("Embedded localization JSON must be valid")
    }

    /// Loads `<EnglishName>.json` next to the running `.exe` when present and valid, falling back to embedded JSON.
    pub fn load(code_or_name: &str) -> Self {
        let lang = find_language(code_or_name)
            .or_else(|| find_language("en"))
            .expect("English localization must exist");
        if let Ok(exe_path) = std::env::current_exe()
            && let Some(dir) = exe_path.parent()
        {
            return Self::load_with_override_dir(lang.code, Some(dir));
        }
        Self::load_embedded(lang.code)
    }

    pub fn load_with_override_dir(
        code_or_name: &str,
        override_dir: Option<&std::path::Path>,
    ) -> Self {
        let lang = find_language(code_or_name)
            .or_else(|| find_language("en"))
            .expect("English localization must exist");
        if let Some(dir) = override_dir {
            let sidecar = dir.join(format!("{}.json", lang.english_name));
            if let Ok(content) = std::fs::read_to_string(&sidecar)
                && let Ok(parsed) = Self::from_json_str(&content, lang.code)
            {
                return parsed;
            }
        }
        Self::load_embedded(lang.code)
    }

    pub fn reason_label(&self, reason: OptimizationReason) -> &str {
        match reason {
            OptimizationReason::LowMemory => &self.low_memory,
            OptimizationReason::Manual => &self.manual,
            OptimizationReason::Schedule => &self.schedule,
        }
    }

    pub fn format_every_hour(&self, hours: i32) -> String {
        self.every_hour.replace("{0}", &hours.to_string())
    }

    pub fn format_below_percent(&self, pct: i32) -> String {
        self.when_free_physical_memory_is_below
            .replace("{0}", &pct.to_string())
    }

    pub fn format_auto_opt_interval(&self, mins: u32) -> String {
        self.auto_optimization_interval
            .replace("{0}", &mins.to_string())
    }

    pub fn format_hotkey_in_use(&self, hotkey: &str) -> String {
        self.hotkey_is_in_use_by_operating_system
            .replace("{0}", hotkey)
    }

    pub fn format_area_not_supported(&self, area: &str) -> String {
        self.error_memory_area_optimization_not_supported
            .replace("{0}", area)
    }

    pub fn format_admin_required(&self, privilege: &str) -> String {
        self.error_admin_privilege_required
            .replace("{0}", privilege)
    }

    pub fn format_reset_error(&self, err: &str) -> String {
        self.error_reset_command.replace("{0}", err)
    }

    pub fn format_updated_to(&self, version: &str) -> String {
        self.updated_to_version.replace("{0}", version)
    }

    fn fields_mut(&mut self) -> [(&'static str, &mut String); 73] {
        [
            ("About", &mut self.about),
            ("Add", &mut self.add),
            ("AlwaysOnTop", &mut self.always_on_top),
            ("AutoOptimization", &mut self.auto_optimization),
            (
                "AutoOptimizationInterval",
                &mut self.auto_optimization_interval,
            ),
            ("AutoUpdate", &mut self.auto_update),
            ("Background", &mut self.background),
            ("Close", &mut self.close),
            ("CloseAfterOptimization", &mut self.close_after_optimization),
            (
                "CloseToTheNotificationArea",
                &mut self.close_to_the_notification_area,
            ),
            ("Collapse", &mut self.collapse),
            ("CombinedPageList", &mut self.combined_page_list),
            (
                "CreateStartMenuShortcut",
                &mut self.create_start_menu_shortcut,
            ),
            ("DangerLevel", &mut self.danger_level),
            ("Donate", &mut self.donate),
            ("DonationMessage", &mut self.donation_message),
            ("DonationTitle", &mut self.donation_title),
            ("Error", &mut self.error),
            (
                "ErrorAdminPrivilegeRequired",
                &mut self.error_admin_privilege_required,
            ),
            ("ErrorCanNotSaveLog", &mut self.error_can_not_save_log),
            (
                "ErrorMemoryAreaOptimizationNotSupported",
                &mut self.error_memory_area_optimization_not_supported,
            ),
            ("ErrorResetCommand", &mut self.error_reset_command),
            ("EveryHour", &mut self.every_hour),
            ("Exit", &mut self.exit),
            ("Expand", &mut self.expand),
            ("Free", &mut self.free),
            ("GarbageCollector", &mut self.garbage_collector),
            ("Help", &mut self.help),
            (
                "HotkeyIsInUseByOperatingSystem",
                &mut self.hotkey_is_in_use_by_operating_system,
            ),
            ("Invalid", &mut self.invalid),
            ("LowMemory", &mut self.low_memory),
            ("Manual", &mut self.manual),
            ("MemoryAreas", &mut self.memory_areas),
            ("MemoryOptimized", &mut self.memory_optimized),
            ("MemoryUsage", &mut self.memory_usage),
            ("Minimize", &mut self.minimize),
            ("ModifiedFileCache", &mut self.modified_file_cache),
            ("ModifiedPageList", &mut self.modified_page_list),
            ("No", &mut self.no),
            ("OptimizationHotkey", &mut self.optimization_hotkey),
            ("Optimize", &mut self.optimize),
            (
                "OptimizeOnMiddleMouseClick",
                &mut self.optimize_on_middle_mouse_click,
            ),
            ("Optimizing", &mut self.optimizing),
            ("PhysicalMemory", &mut self.physical_memory),
            ("ProcessExclusionList", &mut self.process_exclusion_list),
            ("Reason", &mut self.reason),
            ("RegistryCache", &mut self.registry_cache),
            ("Remove", &mut self.remove),
            ("Reset", &mut self.reset),
            ("ResetCommand", &mut self.reset_command),
            ("ResetConfirmation", &mut self.reset_confirmation),
            ("RunOnLowPriority", &mut self.run_on_low_priority),
            ("RunOnStartup", &mut self.run_on_startup),
            ("Schedule", &mut self.schedule),
            ("Seconds", &mut self.seconds),
            ("Settings", &mut self.settings),
            ("ShowMemoryUsage", &mut self.show_memory_usage),
            (
                "ShowOptimizationNotifications",
                &mut self.show_optimization_notifications,
            ),
            ("ShowVirtualMemory", &mut self.show_virtual_memory),
            ("StandbyList", &mut self.standby_list),
            (
                "StandbyListLowPriority",
                &mut self.standby_list_low_priority,
            ),
            ("StartMinimized", &mut self.start_minimized),
            ("SystemFileCache", &mut self.system_file_cache),
            ("Text", &mut self.text),
            ("TrayIcon", &mut self.tray_icon),
            ("UpdatedToVersion", &mut self.updated_to_version),
            ("Used", &mut self.used),
            (
                "UseTransparentBackground",
                &mut self.use_transparent_background,
            ),
            ("VirtualMemory", &mut self.virtual_memory),
            (
                "WhenFreePhysicalMemoryIsBelow",
                &mut self.when_free_physical_memory_is_below,
            ),
            ("WarningLevel", &mut self.warning_level),
            ("WorkingSet", &mut self.working_set),
            ("Yes", &mut self.yes),
        ]
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawThemeJson {
    accent: String,
    memory_bar_indicator_background: String,
    memory_bar_track_background: String,
    primary_background: String,
    primary_border: String,
    secondary_background: String,
    secondary_border: String,
    secondary_disabled: String,
    secondary_foreground: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemePalette {
    pub kind: ThemeKind,
    pub accent: Rgba,
    pub memory_bar_indicator_background: Rgba,
    pub memory_bar_track_background: Rgba,
    pub primary_background: Rgba,
    pub primary_border: Rgba,
    pub secondary_background: Rgba,
    pub secondary_border: Rgba,
    pub secondary_disabled: Rgba,
    pub secondary_foreground: Rgba,
}

const DARK_THEME_JSON: &str = include_str!("../assets/Themes/DarkTheme.json");
const LIGHT_THEME_JSON: &str = include_str!("../assets/Themes/LightTheme.json");

pub fn load_theme(kind: ThemeKind) -> ThemePalette {
    let raw_str = match kind {
        ThemeKind::Dark => DARK_THEME_JSON,
        ThemeKind::Light => LIGHT_THEME_JSON,
    };
    let parsed: RawThemeJson = serde_json::from_str(raw_str.trim_start_matches('\u{feff}'))
        .expect("Embedded theme JSON must be valid");
    let parse_hex = |s: &str, fallback: Rgba| Rgba::from_hex(s).unwrap_or(fallback);

    ThemePalette {
        kind,
        accent: parse_hex(&parsed.accent, Rgba::rgb(0x00, 0xAE, 0xF7)),
        memory_bar_indicator_background: parse_hex(
            &parsed.memory_bar_indicator_background,
            Rgba::rgb(0xE0, 0x36, 0x0A),
        ),
        memory_bar_track_background: parse_hex(
            &parsed.memory_bar_track_background,
            Rgba::rgb(0x00, 0xAA, 0x41),
        ),
        primary_background: parse_hex(&parsed.primary_background, Rgba::rgb(0x20, 0x20, 0x20)),
        primary_border: parse_hex(&parsed.primary_border, Rgba::rgb(0x30, 0x30, 0x30)),
        secondary_background: parse_hex(&parsed.secondary_background, Rgba::rgb(0x2C, 0x2C, 0x2C)),
        secondary_border: parse_hex(&parsed.secondary_border, Rgba::rgb(0x70, 0x70, 0x70)),
        secondary_disabled: parse_hex(&parsed.secondary_disabled, Rgba::rgb(0x99, 0x99, 0x99)),
        secondary_foreground: parse_hex(&parsed.secondary_foreground, Rgba::rgb(0xFF, 0xFF, 0xFF)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NamedColor {
    pub name: &'static str,
    pub color: Rgba,
}

const fn nc(name: &'static str, r: u8, g: u8, b: u8) -> NamedColor {
    NamedColor {
        name,
        color: Rgba::rgb(r, g, b),
    }
}

/// All 140 opaque `System.Drawing.Color` presets sorted by Hue -> Saturation -> Brightness,
/// matching C# `ThemeManager.Brushes`.
pub const TRAY_PRESET_COLORS: &[NamedColor] = &[
    nc("Black", 0x00, 0x00, 0x00),
    nc("DimGray", 0x69, 0x69, 0x69),
    nc("Gray", 0x80, 0x80, 0x80),
    nc("DarkGray", 0xA9, 0xA9, 0xA9),
    nc("Silver", 0xC0, 0xC0, 0xC0),
    nc("LightGray", 0xD3, 0xD3, 0xD3),
    nc("Gainsboro", 0xDC, 0xDC, 0xDC),
    nc("WhiteSmoke", 0xF5, 0xF5, 0xF5),
    nc("White", 0xFF, 0xFF, 0xFF),
    nc("RosyBrown", 0xBC, 0x8F, 0x8F),
    nc("IndianRed", 0xCD, 0x5C, 0x5C),
    nc("Brown", 0xA5, 0x2A, 0x2A),
    nc("Firebrick", 0xB2, 0x22, 0x22),
    nc("LightCoral", 0xF0, 0x80, 0x80),
    nc("Maroon", 0x80, 0x00, 0x00),
    nc("DarkRed", 0x8B, 0x00, 0x00),
    nc("Red", 0xFF, 0x00, 0x00),
    nc("Snow", 0xFF, 0xFA, 0xFA),
    nc("MistyRose", 0xFF, 0xE4, 0xE1),
    nc("Salmon", 0xFA, 0x80, 0x72),
    nc("Tomato", 0xFF, 0x63, 0x47),
    nc("DarkSalmon", 0xE9, 0x96, 0x7A),
    nc("Coral", 0xFF, 0x7F, 0x50),
    nc("OrangeRed", 0xFF, 0x45, 0x00),
    nc("LightSalmon", 0xFF, 0xA0, 0x7A),
    nc("Sienna", 0xA0, 0x52, 0x2D),
    nc("SeaShell", 0xFF, 0xF5, 0xEE),
    nc("Chocolate", 0xD2, 0x69, 0x1E),
    nc("SaddleBrown", 0x8B, 0x45, 0x13),
    nc("SandyBrown", 0xF4, 0xA4, 0x60),
    nc("PeachPuff", 0xFF, 0xDA, 0xB9),
    nc("Peru", 0xCD, 0x85, 0x3F),
    nc("Linen", 0xFA, 0xF0, 0xE6),
    nc("Bisque", 0xFF, 0xE4, 0xC4),
    nc("DarkOrange", 0xFF, 0x8C, 0x00),
    nc("BurlyWood", 0xDE, 0xB8, 0x87),
    nc("Tan", 0xD2, 0xB4, 0x8C),
    nc("AntiqueWhite", 0xFA, 0xEB, 0xD7),
    nc("NavajoWhite", 0xFF, 0xDE, 0xAD),
    nc("BlanchedAlmond", 0xFF, 0xEB, 0xCD),
    nc("PapayaWhip", 0xFF, 0xEF, 0xD5),
    nc("Moccasin", 0xFF, 0xE4, 0xB5),
    nc("Orange", 0xFF, 0xA5, 0x00),
    nc("Wheat", 0xF5, 0xDE, 0xB3),
    nc("OldLace", 0xFD, 0xF5, 0xE6),
    nc("FloralWhite", 0xFF, 0xFA, 0xF0),
    nc("DarkGoldenrod", 0xB8, 0x86, 0x0B),
    nc("Goldenrod", 0xDA, 0xA5, 0x20),
    nc("Cornsilk", 0xFF, 0xF8, 0xDC),
    nc("Gold", 0xFF, 0xD7, 0x00),
    nc("Khaki", 0xF0, 0xE6, 0x8C),
    nc("LemonChiffon", 0xFF, 0xFA, 0xCD),
    nc("PaleGoldenrod", 0xEE, 0xE8, 0xAA),
    nc("DarkKhaki", 0xBD, 0xB7, 0x6B),
    nc("Beige", 0xF5, 0xF5, 0xDC),
    nc("LightGoldenrodYellow", 0xFA, 0xFA, 0xD2),
    nc("Olive", 0x80, 0x80, 0x00),
    nc("Yellow", 0xFF, 0xFF, 0x00),
    nc("LightYellow", 0xFF, 0xFF, 0xE0),
    nc("Ivory", 0xFF, 0xFF, 0xF0),
    nc("OliveDrab", 0x6B, 0x8E, 0x23),
    nc("YellowGreen", 0x9A, 0xCD, 0x32),
    nc("DarkOliveGreen", 0x55, 0x6B, 0x2F),
    nc("GreenYellow", 0xAD, 0xFF, 0x2F),
    nc("Chartreuse", 0x7F, 0xFF, 0x00),
    nc("LawnGreen", 0x7C, 0xFC, 0x00),
    nc("DarkSeaGreen", 0x8F, 0xBC, 0x8B),
    nc("ForestGreen", 0x22, 0x8B, 0x22),
    nc("LimeGreen", 0x32, 0xCD, 0x32),
    nc("LightGreen", 0x90, 0xEE, 0x90),
    nc("PaleGreen", 0x98, 0xFB, 0x98),
    nc("DarkGreen", 0x00, 0x64, 0x00),
    nc("Green", 0x00, 0x80, 0x00),
    nc("Lime", 0x00, 0xFF, 0x00),
    nc("Honeydew", 0xF0, 0xFF, 0xF0),
    nc("SeaGreen", 0x2E, 0x8B, 0x57),
    nc("MediumSeaGreen", 0x3C, 0xB3, 0x71),
    nc("SpringGreen", 0x00, 0xFF, 0x7F),
    nc("MintCream", 0xF5, 0xFF, 0xFA),
    nc("MediumSpringGreen", 0x00, 0xFA, 0x9A),
    nc("MediumAquamarine", 0x66, 0xCD, 0xAA),
    nc("Aquamarine", 0x7F, 0xFF, 0xD4),
    nc("Turquoise", 0x40, 0xE0, 0xD0),
    nc("LightSeaGreen", 0x20, 0xB2, 0xAA),
    nc("MediumTurquoise", 0x48, 0xD1, 0xCC),
    nc("DarkSlateGray", 0x2F, 0x4F, 0x4F),
    nc("PaleTurquoise", 0xAF, 0xEE, 0xEE),
    nc("Teal", 0x00, 0x80, 0x80),
    nc("DarkCyan", 0x00, 0x8B, 0x8B),
    nc("Cyan", 0x00, 0xFF, 0xFF),
    nc("Aqua", 0x00, 0xFF, 0xFF),
    nc("LightCyan", 0xE0, 0xFF, 0xFF),
    nc("Azure", 0xF0, 0xFF, 0xFF),
    nc("DarkTurquoise", 0x00, 0xCE, 0xD1),
    nc("CadetBlue", 0x5F, 0x9E, 0xA0),
    nc("PowderBlue", 0xB0, 0xE0, 0xE6),
    nc("LightBlue", 0xAD, 0xD8, 0xE6),
    nc("DeepSkyBlue", 0x00, 0xBF, 0xFF),
    nc("SkyBlue", 0x87, 0xCE, 0xEB),
    nc("LightSkyBlue", 0x87, 0xCE, 0xFA),
    nc("SteelBlue", 0x46, 0x82, 0xB4),
    nc("AliceBlue", 0xF0, 0xF8, 0xFF),
    nc("DodgerBlue", 0x1E, 0x90, 0xFF),
    nc("SlateGray", 0x70, 0x80, 0x90),
    nc("LightSlateGray", 0x77, 0x88, 0x99),
    nc("LightSteelBlue", 0xB0, 0xC4, 0xDE),
    nc("CornflowerBlue", 0x64, 0x95, 0xED),
    nc("RoyalBlue", 0x41, 0x69, 0xE1),
    nc("MidnightBlue", 0x19, 0x19, 0x70),
    nc("Lavender", 0xE6, 0xE6, 0xFA),
    nc("Navy", 0x00, 0x00, 0x80),
    nc("DarkBlue", 0x00, 0x00, 0x8B),
    nc("MediumBlue", 0x00, 0x00, 0xCD),
    nc("Blue", 0x00, 0x00, 0xFF),
    nc("GhostWhite", 0xF8, 0xF8, 0xFF),
    nc("SlateBlue", 0x6A, 0x5A, 0xCD),
    nc("DarkSlateBlue", 0x48, 0x3D, 0x8B),
    nc("MediumSlateBlue", 0x7B, 0x68, 0xEE),
    nc("MediumPurple", 0x93, 0x70, 0xDB),
    nc("BlueViolet", 0x8A, 0x2B, 0xE2),
    nc("Indigo", 0x4B, 0x00, 0x82),
    nc("DarkOrchid", 0x99, 0x32, 0xCC),
    nc("DarkViolet", 0x94, 0x00, 0xD3),
    nc("MediumOrchid", 0xBA, 0x55, 0xD3),
    nc("Thistle", 0xD8, 0xBF, 0xD8),
    nc("Plum", 0xDD, 0xA0, 0xDD),
    nc("Violet", 0xEE, 0x82, 0xEE),
    nc("Purple", 0x80, 0x00, 0x80),
    nc("DarkMagenta", 0x8B, 0x00, 0x8B),
    nc("Fuchsia", 0xFF, 0x00, 0xFF),
    nc("Magenta", 0xFF, 0x00, 0xFF),
    nc("Orchid", 0xDA, 0x70, 0xD6),
    nc("MediumVioletRed", 0xC7, 0x15, 0x85),
    nc("DeepPink", 0xFF, 0x14, 0x93),
    nc("HotPink", 0xFF, 0x69, 0xB4),
    nc("LavenderBlush", 0xFF, 0xF0, 0xF5),
    nc("PaleVioletRed", 0xDB, 0x70, 0x93),
    nc("Crimson", 0xDC, 0x14, 0x3C),
    nc("Pink", 0xFF, 0xC0, 0xCB),
    nc("LightPink", 0xFF, 0xB6, 0xC1),
];

pub fn find_preset_color_name(color: Rgba) -> Option<&'static str> {
    TRAY_PRESET_COLORS
        .iter()
        .find(|nc| nc.color.r == color.r && nc.color.g == color.g && nc.color.b == color.b)
        .map(|nc| nc.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_30_localizations_embed_and_parse_validly() {
        assert_eq!(SUPPORTED_LANGUAGES.len(), 30);
        for lang in SUPPORTED_LANGUAGES {
            let loc = Localization::load_embedded(lang.code);
            assert!(!loc.optimize.is_empty(), "{} optimize empty", lang.code);
            assert!(
                !loc.physical_memory.is_empty(),
                "{} physical_memory empty",
                lang.code
            );
        }
    }

    #[test]
    fn rtl_languages_flagged_correctly() {
        assert!(find_language("ar").unwrap().is_rtl);
        assert!(find_language("he").unwrap().is_rtl);
        assert!(find_language("fa").unwrap().is_rtl);
        assert!(!find_language("en").unwrap().is_rtl);
        assert!(!find_language("tr").unwrap().is_rtl);
    }

    #[test]
    fn capitalize_matches_upstream_rules() {
        assert_eq!(capitalize(""), "");
        assert_eq!(capitalize("hello world"), "Hello world");
        assert_eq!(
            capitalize("first sentence. second sentence."),
            "First sentence. Second sentence."
        );
        assert_eq!(capitalize("  leading space"), "  Leading space");
        assert_eq!(capitalize_for_locale("işlemler", "tr"), "İşlemler");
        assert_eq!(capitalize_for_locale("İLGİ", "tr"), "İlgi");
    }

    #[test]
    fn sidecar_localization_override_and_fallback() {
        let dir = std::env::temp_dir().join(format!(
            "wmc_i18n_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let en_raw = include_str!("../assets/Localization/English.json");
        let modified = en_raw.replace("\"optimize\"", "\"boost now\"");
        std::fs::write(dir.join("English.json"), modified).unwrap();

        let loaded = Localization::load_with_override_dir("en", Some(&dir));
        assert_eq!(loaded.optimize, "Boost now");

        // Invalid sidecar (empty value) must cleanly fall back to embedded English.
        let invalid = en_raw.replace("\"optimize\"", "\"   \"");
        std::fs::write(dir.join("English.json"), invalid).unwrap();
        let fallback = Localization::load_with_override_dir("en", Some(&dir));
        assert_eq!(fallback.optimize, "Optimize");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn themes_and_tray_presets_parse() {
        let dark = load_theme(ThemeKind::Dark);
        assert_eq!(dark.primary_background, Rgba::rgb(0x20, 0x20, 0x20));
        assert_eq!(dark.accent, Rgba::rgb(0x00, 0xAE, 0xF7));

        let light = load_theme(ThemeKind::Light);
        assert_eq!(light.primary_background, Rgba::rgb(0xFF, 0xFF, 0xFF));
        assert_eq!(light.accent, Rgba::rgb(0x00, 0x78, 0xD4));

        assert_eq!(TRAY_PRESET_COLORS.len(), 140);
        assert_eq!(
            find_preset_color_name(Rgba::rgb(0x00, 0x64, 0x00)),
            Some("DarkGreen")
        );
    }

    #[test]
    fn locale_tag_matching() {
        assert_eq!(match_language_code("en-US"), "en");
        assert_eq!(match_language_code("pt-BR"), "pt-BR");
        assert_eq!(match_language_code("pt-PT"), "pt-PT");
        assert_eq!(match_language_code("zh-CN"), "zh-Hans");
        assert_eq!(match_language_code("zh-TW"), "zh-Hant");
        assert_eq!(match_language_code("xx-YY"), "en");
    }
}
