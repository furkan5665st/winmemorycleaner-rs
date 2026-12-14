use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS,
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DT_CENTER, DT_NOCLIP, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject,
    DrawTextW, FF_MODERN, FIXED_PITCH, GdiFlush, GetDIBits, GetObjectW, HBITMAP, HDC, HFONT,
    HGDIOBJ, OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_ERROR, NIIF_INFO, NIIF_NONE, NIIF_WARNING,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, EndMenu,
    GWLP_USERDATA, GetCursorPos, GetIconInfo, GetMessageW, GetSystemMetrics, GetWindowLongPtrW,
    HICON, ICONINFO, KillTimer, LR_DEFAULTCOLOR, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    TranslateMessage, UnregisterClassW, WM_APP, WM_CLOSE, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP,
    WM_MBUTTONUP, WM_NCDESTROY, WM_NULL, WM_POWERBROADCAST, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::types::{Constants, NotificationLevel, Rgba, TrayIconConfig};

/// Win32 `NOTIFYICONDATAW::szTip` safe cap across Windows shells.
pub const MAX_TOOLTIP_CHARS: usize = 63;

const TRAY_ICON_ID: u32 = 1;
const HOTKEY_ID: i32 = 1;
const TIMER_ROTATE_ID: usize = 1;
const TIMER_ROTATE_MS: u32 = 200;

const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const WM_APP_WAKE: u32 = WM_APP + 2;

const MENU_ID_OPTIMIZE: usize = 1;
const MENU_ID_EXIT: usize = 2;

const ICON_SIZE: i32 = 16;

static APP_ICO_BYTES: &[u8] = include_bytes!("../assets/win-memory-cleaner.ico");
static CLASS_SEQ: AtomicUsize = AtomicUsize::new(1);

/// Commands sent from the UI/monitor thread to the tray & hotkey message loop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    UpdateTray {
        mem_pct: u8,
        virtual_pct: u8,
        phys_label: String,
        virt_label: Option<String>,
        is_optimizing: bool,
        config: TrayIconConfig,
    },
    SetLabels {
        optimize: String,
        exit: String,
        optimizing: String,
    },
    ShowBalloon {
        title: String,
        message: String,
        level: NotificationLevel,
    },
    SetHotkey {
        enabled: bool,
        modifiers: u32,
        vk: u32,
    },
    Shutdown,
}

/// Events emitted from the Win32 tray/hotkey thread back to the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    ToggleWindow,
    TriggerOptimize,
    ExitApp,
    HotkeyRegisterResult(bool),
    PowerResume,
}

struct TrayInner {
    hwnd: isize,
    cmd_tx: mpsc::Sender<TrayCommand>,
    shutting_down: AtomicBool,
    join_handle: Mutex<Option<JoinHandle<()>>>,
}

/// Cloneable handle controlling the background Win32 tray icon and global hotkey thread.
#[derive(Clone)]
pub struct TrayHotkeyHandle {
    inner: Arc<TrayInner>,
}

impl TrayHotkeyHandle {
    /// Spawns the hidden top-level Win32 message-loop thread and registers the tray icon.
    pub fn spawn<F>(on_repaint: F) -> Result<(Self, mpsc::Receiver<TrayEvent>), String>
    where
        F: Fn() + Send + Sync + 'static,
    {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (evt_tx, evt_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<isize, String>>(1);
        let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(on_repaint);

        let join_handle = thread::Builder::new()
            .name("wmc-tray-hotkey".into())
            .spawn(move || run_message_loop(cmd_rx, evt_tx, repaint, ready_tx))
            .map_err(|e| format!("failed to spawn tray thread: {e}"))?;

        let hwnd = ready_rx
            .recv()
            .map_err(|_| "tray thread exited before initialization".to_string())??;

        Ok((
            Self {
                inner: Arc::new(TrayInner {
                    hwnd,
                    cmd_tx,
                    shutting_down: AtomicBool::new(false),
                    join_handle: Mutex::new(Some(join_handle)),
                }),
            },
            evt_rx,
        ))
    }

    /// Sends a command and wakes the Win32 message pump immediately.
    pub fn send(&self, cmd: TrayCommand) -> bool {
        if self.inner.shutting_down.load(Ordering::Acquire) {
            return false;
        }
        if self.inner.cmd_tx.send(cmd).is_err() {
            return false;
        }
        unsafe {
            PostMessageW(self.inner.hwnd as HWND, WM_APP_WAKE, 0, 0);
        }
        true
    }

    pub fn update_tray(
        &self,
        mem_pct: u8,
        virtual_pct: u8,
        phys_label: impl Into<String>,
        virt_label: Option<String>,
        is_optimizing: bool,
        config: TrayIconConfig,
    ) -> bool {
        self.send(TrayCommand::UpdateTray {
            mem_pct,
            virtual_pct,
            phys_label: phys_label.into(),
            virt_label,
            is_optimizing,
            config,
        })
    }

    pub fn set_labels(
        &self,
        optimize: impl Into<String>,
        exit: impl Into<String>,
        optimizing: impl Into<String>,
    ) -> bool {
        self.send(TrayCommand::SetLabels {
            optimize: optimize.into(),
            exit: exit.into(),
            optimizing: optimizing.into(),
        })
    }

    pub fn show_balloon(
        &self,
        title: impl Into<String>,
        message: impl Into<String>,
        level: NotificationLevel,
    ) -> bool {
        self.send(TrayCommand::ShowBalloon {
            title: title.into(),
            message: message.into(),
            level,
        })
    }

    pub fn set_hotkey(&self, enabled: bool, modifiers: u32, vk: u32) -> bool {
        self.send(TrayCommand::SetHotkey {
            enabled,
            modifiers,
            vk,
        })
    }

    /// Requests clean teardown of the tray icon, hotkey, and background thread.
    pub fn shutdown(&self) {
        self.inner.shutdown();
    }
}

impl TrayInner {
    fn shutdown(&self) {
        if !self.shutting_down.swap(true, Ordering::AcqRel) {
            let _ = self.cmd_tx.send(TrayCommand::Shutdown);
            unsafe {
                PostMessageW(self.hwnd as HWND, WM_APP_WAKE, 0, 0);
            }
        }
        if let Ok(mut guard) = self.join_handle.lock()
            && let Some(handle) = guard.take()
            && handle.thread().id() != thread::current().id()
        {
            let _ = handle.join();
        }
    }
}

impl Drop for TrayInner {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Truncates `text` so both Unicode scalar count and UTF-16 code units stay `<= max_chars`.
pub fn truncate_tooltip(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut utf16_units = 0usize;

    for (scalars, ch) in text.chars().enumerate() {
        let ch_units = ch.len_utf16();
        if scalars >= max_chars || utf16_units + ch_units > max_chars {
            break;
        }
        out.push(ch);
        utf16_units += ch_units;
    }
    out
}

/// Formats and truncates the tray tooltip (`<= 63` chars) matching upstream `NotificationService`.
pub fn format_tray_tooltip(
    mem_pct: u8,
    virtual_pct: u8,
    phys_label: &str,
    virt_label: Option<&str>,
    is_optimizing: bool,
    optimizing_label: &str,
) -> String {
    let raw = if is_optimizing {
        optimizing_label.to_uppercase()
    } else if let Some(v_label) = virt_label {
        format!("{phys_label}: {mem_pct}%\n{v_label}: {virtual_pct}%")
    } else {
        format!("{phys_label}: {mem_pct}%")
    };
    truncate_tooltip(&raw, MAX_TOOLTIP_CHARS)
}

/// Picks `(background_color, text_color)` for the 16x16 memory badge.
/// With `use_transparent_background`, state colors shift to the digits so status stays visible.
pub fn select_tray_colors(
    mem_pct: u8,
    is_optimizing: bool,
    config: &TrayIconConfig,
) -> (Option<Rgba>, Rgba) {
    let state_color = if is_optimizing {
        Some(config.optimizing_color)
    } else if mem_pct >= config.danger_level {
        Some(config.danger_color)
    } else if mem_pct >= config.warning_level {
        Some(config.warning_color)
    } else {
        None
    };

    if config.use_transparent_background {
        (None, state_color.unwrap_or(config.text_color))
    } else {
        (
            Some(state_color.unwrap_or(config.background_color)),
            config.text_color,
        )
    }
}

/// Filters modifier bits to the Win32 `RegisterHotKey` flags (`MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN`).
pub const fn map_hotkey_modifiers(modifiers: u32) -> u32 {
    modifiers
        & (Constants::MOD_ALT | Constants::MOD_CONTROL | Constants::MOD_SHIFT | Constants::MOD_WIN)
}

/// Validates that modifiers are non-empty and `vk` is in `A..=Z` or `F1..=F12`.
pub const fn is_valid_hotkey(modifiers: u32, vk: u32) -> bool {
    let mods = map_hotkey_modifiers(modifiers);
    let key_ok = (vk >= 0x41 && vk <= 0x5A) || (vk >= 0x70 && vk <= 0x7B);
    mods != 0 && key_ok
}

/// Selects the ICO directory frame closest to `desired_px` (preferring `>= desired_px` on ties).
pub fn parse_ico_best_frame(ico: &[u8], desired_px: i32) -> Option<&[u8]> {
    if ico.len() < 6 {
        return None;
    }
    let reserved = u16::from_le_bytes([ico[0], ico[1]]);
    let icon_type = u16::from_le_bytes([ico[2], ico[3]]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if reserved != 0 || icon_type != 1 || count == 0 || ico.len() < 6 + count * 16 {
        return None;
    }

    let mut best: Option<(i32, bool, &[u8])> = None;
    for i in 0..count {
        let entry = &ico[6 + i * 16..6 + (i + 1) * 16];
        let w = if entry[0] == 0 { 256 } else { entry[0] as i32 };
        let size = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
        let offset = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        let Some(end) = offset.checked_add(size) else {
            continue;
        };
        let Some(slice) = ico.get(offset..end) else {
            continue;
        };

        let diff = (w - desired_px).abs();
        let ge = w >= desired_px;
        let better = match best {
            None => true,
            Some((best_diff, best_ge, _)) => {
                diff < best_diff || (diff == best_diff && ge && !best_ge)
            }
        };
        if better {
            best = Some((diff, ge, slice));
        }
    }

    best.map(|(_, _, slice)| slice)
}

/// Rotates a top-down `width x height` 32bpp BGRA pixel buffer 90 degrees clockwise.
pub fn rotate_bgra_90_cw(src: &[u32], width: usize, height: usize) -> Vec<u32> {
    if width == 0 || height == 0 || src.len() != width * height {
        return Vec::new();
    }
    let mut dst = vec![0_u32; width * height];
    for y in 0..height {
        for x in 0..width {
            let nx = height - 1 - y;
            let ny = x;
            dst[ny * height + nx] = src[y * width + x];
        }
    }
    dst
}

fn rounded_rect_coverage(x: usize, y: usize) -> u8 {
    // 4x4 supersampled coverage of a [0,16]x[0,16] rounded square with corner radius 5.
    const R: f32 = 5.0;
    let mut hits = 0_u32;
    for sy in 0..4 {
        for sx in 0..4 {
            let px = x as f32 + (sx as f32 + 0.5) * 0.25;
            let py = y as f32 + (sy as f32 + 0.5) * 0.25;
            let dx = if px < R {
                R - px
            } else if px > 16.0 - R {
                px - (16.0 - R)
            } else {
                0.0
            };
            let dy = if py < R {
                R - py
            } else if py > 16.0 - R {
                py - (16.0 - R)
            } else {
                0.0
            };
            if dx * dx + dy * dy <= R * R {
                hits += 1;
            }
        }
    }
    ((hits * 255 + 8) / 16) as u8
}

/// Composites a 16x16 premultiplied 32bpp BGRA icon (`0xAARRGGBB`) from glyph coverage (`0..=255`).
pub fn composite_memory_icon_pixels(
    bg_color: Option<Rgba>,
    text_color: Rgba,
    glyph_coverage: &[u8; 16 * 16],
) -> [u32; 16 * 16] {
    let mut out = [0_u32; 16 * 16];
    let text_alpha_norm = text_color.a as f32 / 255.0;

    for y in 0..16 {
        for x in 0..16 {
            let idx = y * 16 + x;

            let (bg_a, bg_r_pm, bg_g_pm, bg_b_pm) = match bg_color {
                Some(bg) => {
                    let shape_cov = rounded_rect_coverage(x, y) as f32 / 255.0;
                    let a = shape_cov * (bg.a as f32 / 255.0);
                    (a * 255.0, bg.r as f32 * a, bg.g as f32 * a, bg.b as f32 * a)
                }
                None => (0.0, 0.0, 0.0, 0.0),
            };

            let cov = glyph_coverage[idx] as f32 / 255.0;
            let fg_a = (cov * text_alpha_norm).clamp(0.0, 1.0);
            let inv_fg = 1.0 - fg_a;

            let out_a = (255.0 * fg_a + bg_a * inv_fg).round().clamp(0.0, 255.0) as u8;
            let out_r = (text_color.r as f32 * fg_a + bg_r_pm * inv_fg)
                .round()
                .clamp(0.0, out_a as f32) as u8;
            let out_g = (text_color.g as f32 * fg_a + bg_g_pm * inv_fg)
                .round()
                .clamp(0.0, out_a as f32) as u8;
            let out_b = (text_color.b as f32 * fg_a + bg_b_pm * inv_fg)
                .round()
                .clamp(0.0, out_a as f32) as u8;

            out[idx] = ((out_a as u32) << 24)
                | ((out_r as u32) << 16)
                | ((out_g as u32) << 8)
                | (out_b as u32);
        }
    }

    out
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn write_utf16_fixed<const N: usize>(buf: &mut [u16; N], text: &str, max_units: usize) {
    buf.fill(0);
    let cap = max_units.min(N.saturating_sub(1));
    let mut written = 0usize;
    for ch in text.chars() {
        let len = ch.len_utf16();
        if written + len > cap {
            break;
        }
        let mut tmp = [0_u16; 2];
        let encoded = ch.encode_utf16(&mut tmp);
        buf[written..written + encoded.len()].copy_from_slice(encoded);
        written += encoded.len();
    }
}

fn top_down_bmi(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Creates a 32bpp ARGB `HICON` from top-down premultiplied BGRA pixels (`0xAARRGGBB`).
unsafe fn hicon_from_bgra(pixels: &[u32], width: i32, height: i32) -> Option<HICON> {
    if width <= 0 || height <= 0 || pixels.len() != (width * height) as usize {
        return None;
    }

    let bmi = top_down_bmi(width, height);
    let mut bits_ptr: *mut c_void = ptr::null_mut();
    let hbm_color: HBITMAP = unsafe {
        CreateDIBSection(
            ptr::null_mut(),
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            ptr::null_mut(),
            0,
        )
    };
    if hbm_color.is_null() || bits_ptr.is_null() {
        if !hbm_color.is_null() {
            unsafe { DeleteObject(hbm_color as HGDIOBJ) };
        }
        return None;
    }

    unsafe {
        ptr::copy_nonoverlapping(pixels.as_ptr(), bits_ptr as *mut u32, pixels.len());
    }

    // 1bpp mask: 2-byte aligned per scanline; all-zero lets Windows use 32bpp per-pixel alpha.
    let stride = (((width + 15) / 16) * 2) as usize;
    let mask_bytes = vec![0_u8; stride * height as usize];
    let hbm_mask =
        unsafe { CreateBitmap(width, height, 1, 1, mask_bytes.as_ptr() as *const c_void) };
    if hbm_mask.is_null() {
        unsafe { DeleteObject(hbm_color as HGDIOBJ) };
        return None;
    }

    let info = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: hbm_mask,
        hbmColor: hbm_color,
    };
    let icon = unsafe { CreateIconIndirect(&info) };

    unsafe {
        DeleteObject(hbm_mask as HGDIOBJ);
        DeleteObject(hbm_color as HGDIOBJ);
    }

    if icon.is_null() { None } else { Some(icon) }
}

/// Renders the 16x16 2-digit percentage glyph coverage via GDI `CreateDIBSection` + `DrawTextW`.
/// Drawing white-on-black extracts clean alpha coverage because GDI leaves alpha=0 on 32bpp DIBs.
fn render_digit_coverage(mem_pct: u8) -> [u8; 16 * 16] {
    let mut coverage = [0_u8; 16 * 16];
    let text = format!("{:02}", mem_pct.min(99));
    let wide_text = to_wide(&text);
    let font_name = to_wide("Consolas");

    unsafe {
        let hdc: HDC = CreateCompatibleDC(ptr::null_mut());
        if hdc.is_null() {
            return coverage;
        }

        let bmi = top_down_bmi(ICON_SIZE, ICON_SIZE);
        let mut bits_ptr: *mut c_void = ptr::null_mut();
        let hbm = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, ptr::null_mut(), 0);
        if hbm.is_null() || bits_ptr.is_null() {
            if !hbm.is_null() {
                DeleteObject(hbm as HGDIOBJ);
            }
            DeleteDC(hdc);
            return coverage;
        }

        ptr::write_bytes(bits_ptr as *mut u32, 0, 16 * 16);

        let hfont: HFONT = CreateFontW(
            -14,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            ANTIALIASED_QUALITY as u32,
            (FIXED_PITCH | FF_MODERN) as u32,
            font_name.as_ptr(),
        );

        let old_bm = SelectObject(hdc, hbm as HGDIOBJ);
        let old_font = if !hfont.is_null() {
            SelectObject(hdc, hfont as HGDIOBJ)
        } else {
            ptr::null_mut()
        };

        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, 0x00FF_FFFF as COLORREF);

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: ICON_SIZE,
            bottom: ICON_SIZE,
        };
        DrawTextW(
            hdc,
            wide_text.as_ptr(),
            -1,
            &mut rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP,
        );
        GdiFlush();

        let src = std::slice::from_raw_parts(bits_ptr as *const u32, 16 * 16);
        for (i, &px) in src.iter().enumerate() {
            let r = ((px >> 16) & 0xFF) as u8;
            let g = ((px >> 8) & 0xFF) as u8;
            let b = (px & 0xFF) as u8;
            coverage[i] = r.max(g).max(b);
        }

        if !old_font.is_null() {
            SelectObject(hdc, old_font);
        }
        if !hfont.is_null() {
            DeleteObject(hfont as HGDIOBJ);
        }
        SelectObject(hdc, old_bm);
        DeleteObject(hbm as HGDIOBJ);
        DeleteDC(hdc);
    }

    coverage
}

/// Renders a 16x16 memory-percentage `HICON` ready for `Shell_NotifyIconW`.
pub fn create_memory_usage_hicon(
    mem_pct: u8,
    bg_color: Option<Rgba>,
    text_color: Rgba,
) -> Option<HICON> {
    let cov = render_digit_coverage(mem_pct);
    let pixels = composite_memory_icon_pixels(bg_color, text_color, &cov);
    unsafe { hicon_from_bgra(&pixels, ICON_SIZE, ICON_SIZE) }
}

unsafe fn extract_icon_bgra(icon: HICON) -> Option<(Vec<u32>, i32, i32)> {
    let mut ii = ICONINFO::default();
    if unsafe { GetIconInfo(icon, &mut ii) } == 0 {
        return None;
    }

    let mut result = None;
    if !ii.hbmColor.is_null() {
        let mut bm = BITMAP::default();
        if unsafe {
            GetObjectW(
                ii.hbmColor as HGDIOBJ,
                size_of::<BITMAP>() as i32,
                &mut bm as *mut _ as *mut c_void,
            )
        } > 0
            && bm.bmWidth > 0
            && bm.bmHeight > 0
        {
            let w = bm.bmWidth;
            let h = bm.bmHeight;
            let hdc = unsafe { CreateCompatibleDC(ptr::null_mut()) };
            if !hdc.is_null() {
                let mut bmi = top_down_bmi(w, h);
                let mut pixels = vec![0_u32; (w * h) as usize];
                let rows = unsafe {
                    GetDIBits(
                        hdc,
                        ii.hbmColor,
                        0,
                        h as u32,
                        pixels.as_mut_ptr() as *mut c_void,
                        &mut bmi,
                        DIB_RGB_COLORS,
                    )
                };
                unsafe { DeleteDC(hdc) };
                if rows > 0 {
                    result = Some((pixels, w, h));
                }
            }
        }
    }

    if !ii.hbmColor.is_null() {
        unsafe { DeleteObject(ii.hbmColor as HGDIOBJ) };
    }
    if !ii.hbmMask.is_null() {
        unsafe { DeleteObject(ii.hbmMask as HGDIOBJ) };
    }
    result
}

/// Loads the embedded `.ico` frame at small-icon metric size and pre-builds 0/90/180/270deg frames.
struct AppIconFrames {
    base: HICON,
    rotated: [Option<HICON>; 3],
}

impl AppIconFrames {
    fn load() -> Option<Self> {
        let desired = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 48);
        let base = parse_ico_best_frame(APP_ICO_BYTES, desired)
            .and_then(|frame| {
                let h = unsafe {
                    CreateIconFromResourceEx(
                        frame.as_ptr(),
                        frame.len() as u32,
                        1,
                        0x0003_0000,
                        desired,
                        desired,
                        LR_DEFAULTCOLOR,
                    )
                };
                if h.is_null() { None } else { Some(h) }
            })
            .or_else(|| {
                let cov = render_digit_coverage(0);
                let cfg = TrayIconConfig::default();
                let pixels =
                    composite_memory_icon_pixels(Some(cfg.background_color), cfg.text_color, &cov);
                unsafe { hicon_from_bgra(&pixels, ICON_SIZE, ICON_SIZE) }
            })?;

        let rotated = if let Some((px0, w, h)) = unsafe { extract_icon_bgra(base) }
            && w == h
        {
            let px90 = rotate_bgra_90_cw(&px0, w as usize, h as usize);
            let px180 = rotate_bgra_90_cw(&px90, w as usize, h as usize);
            let px270 = rotate_bgra_90_cw(&px180, w as usize, h as usize);
            [
                unsafe { hicon_from_bgra(&px90, w, h) },
                unsafe { hicon_from_bgra(&px180, w, h) },
                unsafe { hicon_from_bgra(&px270, w, h) },
            ]
        } else {
            [None, None, None]
        };

        Some(Self { base, rotated })
    }

    fn frame(&self, step: usize) -> HICON {
        match step % 4 {
            0 => self.base,
            1 => self.rotated[0].unwrap_or(self.base),
            2 => self.rotated[1].unwrap_or(self.base),
            _ => self.rotated[2].unwrap_or(self.base),
        }
    }
}

impl Drop for AppIconFrames {
    fn drop(&mut self) {
        for slot in &mut self.rotated {
            if let Some(icon) = slot.take() {
                unsafe { DestroyIcon(icon) };
            }
        }
        if !self.base.is_null() {
            unsafe { DestroyIcon(self.base) };
            self.base = ptr::null_mut();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct DynamicIconKey {
    pct: u8,
    bg: Option<Rgba>,
    fg: Rgba,
}

struct TrayState {
    hwnd: HWND,
    cmd_rx: mpsc::Receiver<TrayCommand>,
    evt_tx: mpsc::Sender<TrayEvent>,
    repaint: Arc<dyn Fn() + Send + Sync>,
    taskbar_created_msg: u32,

    app_icons: Option<AppIconFrames>,
    dynamic_icon: Option<(DynamicIconKey, HICON)>,
    tooltip: String,
    mem_pct: u8,
    virtual_pct: u8,
    phys_label: String,
    virt_label: Option<String>,
    is_optimizing: bool,
    config: TrayIconConfig,

    optimize_label: String,
    exit_label: String,
    optimizing_label: String,

    rotation_step: usize,
    timer_active: bool,
    hotkey_registered: bool,
    tray_added: bool,
    cleaned_up: bool,
}

impl TrayState {
    fn emit(&self, evt: TrayEvent) {
        let _ = self.evt_tx.send(evt);
        (self.repaint)();
    }

    fn current_hicon(&mut self) -> HICON {
        if self.config.show_memory_usage {
            let display_pct = self.mem_pct.min(99);
            let (bg, fg) = select_tray_colors(self.mem_pct, self.is_optimizing, &self.config);
            let key = DynamicIconKey {
                pct: display_pct,
                bg,
                fg,
            };

            if let Some((cached_key, cached_icon)) = self.dynamic_icon
                && cached_key == key
            {
                return cached_icon;
            }

            if let Some(new_icon) = create_memory_usage_hicon(display_pct, bg, fg) {
                let old = self.dynamic_icon.replace((key, new_icon));
                if let Some((_, old_icon)) = old {
                    unsafe { DestroyIcon(old_icon) };
                }
                return new_icon;
            }
        } else if let Some((_, old_icon)) = self.dynamic_icon.take() {
            unsafe { DestroyIcon(old_icon) };
        }

        self.app_icons
            .as_ref()
            .map(|f| {
                f.frame(if self.is_optimizing {
                    self.rotation_step
                } else {
                    0
                })
            })
            .unwrap_or(ptr::null_mut())
    }

    fn make_nid(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_ID,
            uCallbackMessage: WM_TRAY_CALLBACK,
            ..Default::default()
        }
    }

    fn sync_tray(&mut self, add: bool) {
        let icon = self.current_hicon();
        let mut nid = self.make_nid();
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.hIcon = icon;
        write_utf16_fixed(&mut nid.szTip, &self.tooltip, MAX_TOOLTIP_CHARS);

        let msg = if add || !self.tray_added {
            NIM_ADD
        } else {
            NIM_MODIFY
        };
        let ok = unsafe { Shell_NotifyIconW(msg, &nid) } != 0;
        if msg == NIM_ADD && ok {
            self.tray_added = true;
        }
    }

    fn sync_rotation_timer(&mut self) {
        let should_spin = self.is_optimizing && !self.config.show_memory_usage;
        if should_spin && !self.timer_active {
            unsafe {
                SetTimer(self.hwnd, TIMER_ROTATE_ID, TIMER_ROTATE_MS, None);
            }
            self.timer_active = true;
        } else if !should_spin && self.timer_active {
            unsafe {
                KillTimer(self.hwnd, TIMER_ROTATE_ID);
            }
            self.timer_active = false;
            self.rotation_step = 0;
        }
    }

    fn show_balloon(&self, title: &str, message: &str, level: NotificationLevel) {
        if !self.tray_added {
            return;
        }
        let mut nid = self.make_nid();
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = match level {
            NotificationLevel::None => NIIF_NONE,
            NotificationLevel::Information => NIIF_INFO,
            NotificationLevel::Warning => NIIF_WARNING,
            NotificationLevel::Error => NIIF_ERROR,
        };
        nid.Anonymous.uTimeout = 5000;
        write_utf16_fixed(&mut nid.szInfoTitle, title, 63);
        write_utf16_fixed(&mut nid.szInfo, message, 255);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn set_hotkey(&mut self, enabled: bool, modifiers: u32, vk: u32) {
        if self.hotkey_registered {
            unsafe {
                UnregisterHotKey(self.hwnd, HOTKEY_ID);
            }
            self.hotkey_registered = false;
        }

        if !enabled {
            self.emit(TrayEvent::HotkeyRegisterResult(true));
            return;
        }

        let ok = if is_valid_hotkey(modifiers, vk) {
            let mapped = map_hotkey_modifiers(modifiers);
            unsafe { RegisterHotKey(self.hwnd, HOTKEY_ID, mapped, vk) != 0 }
        } else {
            false
        };
        self.hotkey_registered = ok;
        self.emit(TrayEvent::HotkeyRegisterResult(ok));
    }

    fn refresh_tooltip(&mut self) {
        self.tooltip = format_tray_tooltip(
            self.mem_pct,
            self.virtual_pct,
            &self.phys_label,
            self.virt_label.as_deref(),
            self.is_optimizing,
            &self.optimizing_label,
        );
    }

    fn handle_commands(&mut self) -> bool {
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            match cmd {
                TrayCommand::UpdateTray {
                    mem_pct,
                    virtual_pct,
                    phys_label,
                    virt_label,
                    is_optimizing,
                    config,
                } => {
                    self.mem_pct = mem_pct;
                    self.virtual_pct = virtual_pct;
                    self.phys_label = phys_label;
                    self.virt_label = virt_label;
                    self.is_optimizing = is_optimizing;
                    self.config = config;
                    self.refresh_tooltip();
                    self.sync_rotation_timer();
                    self.sync_tray(false);
                }
                TrayCommand::SetLabels {
                    optimize,
                    exit,
                    optimizing,
                } => {
                    self.optimize_label = optimize;
                    self.exit_label = exit;
                    self.optimizing_label = optimizing;
                    if self.is_optimizing {
                        self.refresh_tooltip();
                        self.sync_tray(false);
                    }
                }
                TrayCommand::ShowBalloon {
                    title,
                    message,
                    level,
                } => {
                    self.show_balloon(&title, &message, level);
                }
                TrayCommand::SetHotkey {
                    enabled,
                    modifiers,
                    vk,
                } => {
                    self.set_hotkey(enabled, modifiers, vk);
                }
                TrayCommand::Shutdown => return true,
            }
        }
        false
    }

    fn show_context_menu(&self) {
        unsafe {
            let hmenu = CreatePopupMenu();
            if hmenu.is_null() {
                return;
            }
            let opt_wide = to_wide(&self.optimize_label);
            let exit_wide = to_wide(&self.exit_label);
            let opt_flags = if self.is_optimizing {
                MF_STRING | MF_GRAYED
            } else {
                MF_STRING
            };

            AppendMenuW(hmenu, opt_flags, MENU_ID_OPTIMIZE, opt_wide.as_ptr());
            AppendMenuW(hmenu, MF_SEPARATOR, 0, ptr::null());
            AppendMenuW(hmenu, MF_STRING, MENU_ID_EXIT, exit_wide.as_ptr());

            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.hwnd);

            let cmd = TrackPopupMenu(
                hmenu,
                TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN | TPM_NONOTIFY | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                ptr::null(),
            );
            DestroyMenu(hmenu);
            // Windows requires a dummy message after TrackPopupMenu so subsequent clicks dismiss cleanly.
            PostMessageW(self.hwnd, WM_NULL, 0, 0);

            match cmd as usize {
                MENU_ID_OPTIMIZE => self.emit(TrayEvent::TriggerOptimize),
                MENU_ID_EXIT => self.emit(TrayEvent::ExitApp),
                _ => {}
            }
        }
    }

    fn cleanup(&mut self) {
        if self.cleaned_up {
            return;
        }
        self.cleaned_up = true;

        if self.timer_active {
            unsafe { KillTimer(self.hwnd, TIMER_ROTATE_ID) };
            self.timer_active = false;
        }
        if self.hotkey_registered {
            unsafe { UnregisterHotKey(self.hwnd, HOTKEY_ID) };
            self.hotkey_registered = false;
        }
        if self.tray_added {
            let nid = self.make_nid();
            unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
            self.tray_added = false;
        }
        if let Some((_, icon)) = self.dynamic_icon.take() {
            unsafe { DestroyIcon(icon) };
        }
        self.app_icons.take();
    }
}

impl Drop for TrayState {
    fn drop(&mut self) {
        self.cleanup();
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut TrayState;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    match msg {
        WM_CLOSE => {
            unsafe { DestroyWindow(hwnd) };
            return 0;
        }
        WM_NCDESTROY => {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            return 0;
        }
        WM_DESTROY => {
            unsafe { (&mut *ptr).cleanup() };
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        WM_APP_WAKE => {
            let should_shutdown = unsafe { (&mut *ptr).handle_commands() };
            if should_shutdown {
                unsafe {
                    EndMenu();
                    DestroyWindow(hwnd);
                }
            }
            return 0;
        }
        _ => {}
    }

    let state = unsafe { &mut *ptr };

    if state.taskbar_created_msg != 0 && msg == state.taskbar_created_msg {
        state.tray_added = false;
        state.sync_tray(true);
        return 0;
    }

    match msg {
        WM_TRAY_CALLBACK => {
            match lparam as u32 {
                WM_LBUTTONUP => state.emit(TrayEvent::ToggleWindow),
                WM_MBUTTONUP if state.config.optimize_on_middle_click => {
                    state.emit(TrayEvent::TriggerOptimize);
                }
                WM_RBUTTONUP => state.show_context_menu(),
                _ => {}
            }
            0
        }
        WM_TIMER if wparam == TIMER_ROTATE_ID => {
            if state.is_optimizing && !state.config.show_memory_usage {
                state.rotation_step = (state.rotation_step + 1) % 4;
                state.sync_tray(false);
            }
            0
        }
        WM_HOTKEY if wparam == HOTKEY_ID as usize => {
            state.emit(TrayEvent::TriggerOptimize);
            0
        }
        WM_POWERBROADCAST => {
            let event = wparam as u32;
            if event == PBT_APMRESUMEAUTOMATIC || event == PBT_APMRESUMESUSPEND {
                state.emit(TrayEvent::PowerResume);
            }
            1
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn run_message_loop(
    cmd_rx: mpsc::Receiver<TrayCommand>,
    evt_tx: mpsc::Sender<TrayEvent>,
    repaint: Arc<dyn Fn() + Send + Sync>,
    ready_tx: mpsc::SyncSender<Result<isize, String>>,
) {
    let seq = CLASS_SEQ.fetch_add(1, Ordering::Relaxed);
    let class_name = to_wide(&format!("WinMemoryCleanerTrayWnd_{seq}"));
    let window_title = to_wide(Constants::APP_TITLE);
    let taskbar_msg_name = to_wide("TaskbarCreated");

    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinstance,
        lpszClassName: class_name.as_ptr(),
        ..Default::default()
    };

    if unsafe { RegisterClassExW(&wc) } == 0 {
        let _ = ready_tx.send(Err("RegisterClassExW failed".into()));
        return;
    }

    // Top-level hidden window (not HWND_MESSAGE) so OS delivers WM_POWERBROADCAST and TaskbarCreated.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            window_title.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };

    if hwnd.is_null() {
        unsafe { UnregisterClassW(class_name.as_ptr(), hinstance) };
        let _ = ready_tx.send(Err("CreateWindowExW failed".into()));
        return;
    }

    let taskbar_created_msg = unsafe { RegisterWindowMessageW(taskbar_msg_name.as_ptr()) };
    let mut state = Box::new(TrayState {
        hwnd,
        cmd_rx,
        evt_tx,
        repaint,
        taskbar_created_msg,
        app_icons: AppIconFrames::load(),
        dynamic_icon: None,
        tooltip: Constants::APP_TITLE.to_string(),
        mem_pct: 0,
        virtual_pct: 0,
        phys_label: "Physical memory".to_string(),
        virt_label: None,
        is_optimizing: false,
        config: TrayIconConfig::default(),
        optimize_label: "Optimize".to_string(),
        exit_label: "Exit".to_string(),
        optimizing_label: "Optimizing".to_string(),
        rotation_step: 0,
        timer_active: false,
        hotkey_registered: false,
        tray_added: false,
        cleaned_up: false,
    });
    state.sync_tray(true);

    let state_ptr = Box::into_raw(state);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
    }

    let _ = ready_tx.send(Ok(hwnd as isize));

    // Process any commands queued right after startup handshake.
    unsafe {
        let should_exit = (&mut *state_ptr).handle_commands();
        if should_exit {
            EndMenu();
            DestroyWindow(hwnd);
        } else {
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        UnregisterClassW(class_name.as_ptr(), hinstance);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_formatting_and_truncation_limit() {
        let long_phys = "Абсолютно очень длинное локализованное название физической памяти";
        let tip = format_tray_tooltip(42, 73, long_phys, Some("Virtual"), false, "Optimizing");
        assert!(tip.chars().count() <= MAX_TOOLTIP_CHARS);
        assert!(tip.encode_utf16().count() <= MAX_TOOLTIP_CHARS);

        let two_line = format_tray_tooltip(
            45,
            62,
            "Physical memory",
            Some("Virtual memory"),
            false,
            "Optimizing",
        );
        assert_eq!(two_line, "Physical memory: 45%\nVirtual memory: 62%");

        let one_line = format_tray_tooltip(45, 62, "Physical memory", None, false, "Optimizing");
        assert_eq!(one_line, "Physical memory: 45%");

        let opt = format_tray_tooltip(45, 62, "Physical memory", None, true, "Optimizing");
        assert_eq!(opt, "OPTIMIZING");

        // Surrogate-pair emoji must not overflow UTF-16 limit of 63 units.
        let emoji = "🚀".repeat(40);
        let truncated = truncate_tooltip(&emoji, MAX_TOOLTIP_CHARS);
        assert!(truncated.encode_utf16().count() <= MAX_TOOLTIP_CHARS);
        assert_eq!(truncated.encode_utf16().count(), 62);
    }

    #[test]
    fn tray_color_selection_states() {
        let mut cfg = TrayIconConfig::default();

        // Normal opaque
        assert_eq!(
            select_tray_colors(50, false, &cfg),
            (Some(cfg.background_color), cfg.text_color)
        );
        // Warning opaque
        assert_eq!(
            select_tray_colors(80, false, &cfg),
            (Some(cfg.warning_color), cfg.text_color)
        );
        // Danger opaque
        assert_eq!(
            select_tray_colors(90, false, &cfg),
            (Some(cfg.danger_color), cfg.text_color)
        );
        // Optimizing overrides danger
        assert_eq!(
            select_tray_colors(95, true, &cfg),
            (Some(cfg.optimizing_color), cfg.text_color)
        );

        // Transparent background shifts status color to digits
        cfg.use_transparent_background = true;
        assert_eq!(select_tray_colors(50, false, &cfg), (None, cfg.text_color));
        assert_eq!(
            select_tray_colors(85, false, &cfg),
            (None, cfg.warning_color)
        );
        assert_eq!(
            select_tray_colors(95, false, &cfg),
            (None, cfg.danger_color)
        );
        assert_eq!(
            select_tray_colors(95, true, &cfg),
            (None, cfg.optimizing_color)
        );
    }

    #[test]
    fn hotkey_modifier_mapping_and_validation() {
        assert_eq!(
            map_hotkey_modifiers(Constants::MOD_CONTROL | Constants::MOD_ALT | 0xFFFF_0000),
            Constants::MOD_CONTROL | Constants::MOD_ALT
        );
        assert!(is_valid_hotkey(
            Constants::MOD_CONTROL | Constants::MOD_SHIFT,
            0x4D
        )); // Ctrl+Shift+M
        assert!(is_valid_hotkey(
            Constants::MOD_ALT | Constants::MOD_SHIFT,
            0x7B
        )); // Alt+Shift+F12
        assert!(!is_valid_hotkey(0, 0x4D));
        assert!(!is_valid_hotkey(Constants::MOD_CONTROL, 0x20)); // Space not in A-Z/F1-F12
    }

    #[test]
    fn bitmap_compositing_and_gdi_hicon_rendering() {
        let mut cov = [0_u8; 16 * 16];
        cov[8 * 16 + 8] = 255;

        // Opaque rounded badge: outer corner (0,0) transparent, center opaque, glyph pixel has text color.
        let bg = Rgba::rgb(0x00, 0x64, 0x00);
        let fg = Rgba::rgb(0xFF, 0xFF, 0xFF);
        let opaque = composite_memory_icon_pixels(Some(bg), fg, &cov);
        assert_eq!(opaque[0] >> 24, 0);
        assert_eq!(opaque[8 * 16 + 7], 0xFF00_6400);
        assert_eq!(opaque[8 * 16 + 8], 0xFFFF_FFFF);

        // Transparent mode: non-glyph pixels are 0x00000000, glyph pixel has text color.
        let transp = composite_memory_icon_pixels(None, fg, &cov);
        assert_eq!(transp[8 * 16 + 7], 0);
        assert_eq!(transp[8 * 16 + 8], 0xFFFF_FFFF);

        // Real GDI DrawTextW + CreateDIBSection + CreateIconIndirect smoke test (no leak).
        let glyph = render_digit_coverage(88);
        assert!(
            glyph.iter().any(|&c| c > 0),
            "Consolas DrawTextW should light up glyph pixels"
        );
        assert_eq!(glyph[0], 0, "top-left corner should not have text overflow");

        let hicon = create_memory_usage_hicon(100, Some(bg), fg).expect("CreateIconIndirect");
        unsafe {
            assert_ne!(DestroyIcon(hicon), 0);
        }

        // Verify glyph fits inside the 16x16 grid without touching top/bottom border rows.
        assert_eq!(&glyph[0..32], &[0_u8; 32]);
        assert_eq!(&glyph[14 * 16..16 * 16], &[0_u8; 32]);
    }

    #[test]
    fn tray_handle_lifecycle_hotkey_and_power_resume() {
        use std::sync::atomic::AtomicUsize;
        use std::time::Duration;

        let repaints = Arc::new(AtomicUsize::new(0));
        let repaints_cb = Arc::clone(&repaints);
        let (handle, evt_rx) = TrayHotkeyHandle::spawn(move || {
            repaints_cb.fetch_add(1, Ordering::Relaxed);
        })
        .expect("spawn tray hotkey handle");

        let mut cfg = TrayIconConfig {
            show_memory_usage: true,
            ..Default::default()
        };
        assert!(handle.update_tray(
            42,
            60,
            "Physical memory",
            Some("Virtual memory".into()),
            false,
            cfg
        ));

        cfg.show_memory_usage = false;
        cfg.optimize_on_middle_click = true;
        assert!(handle.update_tray(42, 60, "Physical memory", None, true, cfg));
        assert!(handle.set_labels("Optimize", "Exit", "Optimizing"));
        assert!(handle.show_balloon("Title", "Done", NotificationLevel::Information));

        // Invalid hotkey returns HotkeyRegisterResult(false); disabling returns true.
        assert!(handle.set_hotkey(true, 0, 0x4D));
        assert_eq!(
            evt_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            TrayEvent::HotkeyRegisterResult(false)
        );

        assert!(handle.set_hotkey(false, 0, 0));
        assert_eq!(
            evt_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            TrayEvent::HotkeyRegisterResult(true)
        );

        // Simulate left-click, middle-click, and OS power resume on the hidden top-level window.
        unsafe {
            PostMessageW(
                handle.inner.hwnd as HWND,
                WM_TRAY_CALLBACK,
                0,
                WM_LBUTTONUP as LPARAM,
            );
            PostMessageW(
                handle.inner.hwnd as HWND,
                WM_TRAY_CALLBACK,
                0,
                WM_MBUTTONUP as LPARAM,
            );
            PostMessageW(
                handle.inner.hwnd as HWND,
                WM_POWERBROADCAST,
                PBT_APMRESUMEAUTOMATIC as WPARAM,
                0,
            );
        }
        assert_eq!(
            evt_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            TrayEvent::ToggleWindow
        );
        assert_eq!(
            evt_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            TrayEvent::TriggerOptimize
        );
        assert_eq!(
            evt_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            TrayEvent::PowerResume
        );
        assert!(repaints.load(Ordering::Relaxed) >= 5);

        handle.shutdown();
        assert!(!handle.set_hotkey(false, 0, 0));
    }

    #[test]
    fn ico_frame_selection_and_90deg_rotation() {
        let frame16 = parse_ico_best_frame(APP_ICO_BYTES, 16).expect("16px frame");
        assert!(frame16.starts_with(b"\x89PNG"));

        let src = vec![
            1, 2, //
            3, 4, //
        ];
        let r90 = rotate_bgra_90_cw(&src, 2, 2);
        assert_eq!(r90, vec![3, 1, 4, 2]);
        let r180 = rotate_bgra_90_cw(&r90, 2, 2);
        assert_eq!(r180, vec![4, 3, 2, 1]);
        let r270 = rotate_bgra_90_cw(&r180, 2, 2);
        assert_eq!(r270, vec![2, 4, 1, 3]);
        let r360 = rotate_bgra_90_cw(&r270, 2, 2);
        assert_eq!(r360, src);

        let frames = AppIconFrames::load().expect("embedded ico frames load");
        assert!(!frames.base.is_null());
        assert!(frames.rotated.iter().all(|h| h.is_some()));
    }
}
