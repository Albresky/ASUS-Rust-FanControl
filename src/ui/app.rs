use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EndPaint, InvalidateRect, ScreenToClient, SelectObject, HBITMAP, HDC, PAINTSTRUCT, SRCCOPY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, DrawIconEx, GetClientRect, GetCursorPos, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, IsZoomed, LoadCursorW, LoadImageW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow,
    SetWindowLongPtrW, ShowWindow, TrackPopupMenu, TranslateMessage, CS_DBLCLKS, CS_HREDRAW,
    CS_VREDRAW, DI_NORMAL, GWLP_USERDATA, HICON, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION,
    HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IDC_ARROW, IMAGE_ICON, LR_DEFAULTSIZE,
    MF_STRING, MINMAXINFO, MSG, SIZE_MINIMIZED, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_MAXIMIZE,
    SW_MINIMIZE, SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WM_COMMAND,
    WM_CONTEXTMENU, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCALCSIZE,
    WM_NCHITTEST, WM_NULL, WM_PAINT, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_SIZE, WNDCLASSEXW,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

const WM_APP_TRAY: u32 = 0x8000 + 2;
const TRAY_ICON_ID: u32 = 1;
const IDM_TRAY_SHOW: usize = 1001;
const IDM_TRAY_EXIT: usize = 1002;

use crate::config::{AppConfig, CloseAction};
use crate::core::mode::{ControlMode, FirmwarePreset};
use crate::core::optimizer::{OptimizationGoal, OptimizationResult};
use crate::core::updater::{apply_verified_file, UpdateManager, UpdateState};
use crate::hardware::resources::{
    copy_to_clipboard, is_autostart_enabled, open_url, save_log_file_dialog,
    set_autostart_enabled, set_window_taskbar_identity, to_wide_null,
};
use crate::hardware::worker::{HardwareWorker, WM_APP_TELEMETRY};
use crate::i18n::{I18n, Language};
use crate::ui::canvas::{FontCache, GdiPlus, InputState, RectF, TextAlign, UiCtx};
use crate::ui::cores_view::{render_cores_view, CoresAction, CoresViewState};
use crate::ui::curve_view::{render_curve_view, CurveAction, CurveSubTab};
use crate::ui::monitor_view::{render_monitor_view, MonitorAction};
use crate::ui::settings_view::{render_settings_view, SettingsAction, SettingsTab};
use crate::ui::theme::{Color, Palette};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MainPage {
    Monitor,
    Cores,
    Curve,
    Settings,
}

impl MainPage {
    fn label<'a>(self, tr: &'a I18n) -> &'a str {
        match self {
            MainPage::Monitor => &tr.nav_monitor,
            MainPage::Cores => &tr.nav_cores,
            MainPage::Curve => &tr.nav_curve,
            MainPage::Settings => &tr.nav_settings,
        }
    }
}

struct BackBuffer {
    hdc: HDC,
    bmp: HBITMAP,
    w: i32,
    h: i32,
}

impl BackBuffer {
    fn new() -> Self {
        Self {
            hdc: std::ptr::null_mut(),
            bmp: std::ptr::null_mut(),
            w: 0,
            h: 0,
        }
    }

    fn ensure(&mut self, screen_dc: HDC, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        if !self.hdc.is_null() && self.w == w && self.h == h {
            return;
        }
        self.clear();
        unsafe {
            let dc = CreateCompatibleDC(screen_dc);
            let bmp = CreateCompatibleBitmap(screen_dc, w, h);
            SelectObject(dc, bmp as *mut _);
            self.hdc = dc;
            self.bmp = bmp;
            self.w = w;
            self.h = h;
        }
    }

    fn clear(&mut self) {
        unsafe {
            if !self.bmp.is_null() {
                DeleteObject(self.bmp as *mut _);
                self.bmp = std::ptr::null_mut();
            }
            if !self.hdc.is_null() {
                DeleteDC(self.hdc);
                self.hdc = std::ptr::null_mut();
            }
        }
        self.w = 0;
        self.h = 0;
    }
}

impl Drop for BackBuffer {
    fn drop(&mut self) {
        self.clear();
    }
}

struct AppState {
    hwnd: HWND,
    worker: HardwareWorker,
    updater: UpdateManager,
    apply_after_download: bool,
    cfg: AppConfig,
    config_path: PathBuf,
    tr: I18n,
    loaded_lang: Language,
    page: MainPage,
    cores_state: CoresViewState,
    settings_tab: SettingsTab,
    curve_sub_tab: CurveSubTab,
    curve_channel: usize,
    opt_goal: OptimizationGoal,
    opt_preview: Option<(OptimizationResult, Option<OptimizationResult>)>,
    log_scroll: usize,
    log_sel: Option<(usize, usize)>,
    about_scroll: usize,
    show_close_modal: bool,
    modal_dont_ask: bool,
    palette: Palette,
    gdiplus: GdiPlus,
    fonts: FontCache,
    backbuffer: BackBuffer,
    input: InputState,
    dpi: u32,
    title_icon: HICON,
    tray_active: bool,
    taskbar_created_msg: u32,
    toast: Option<(String, Instant)>,
}

impl Drop for AppState {
    fn drop(&mut self) {
        self.remove_tray_icon();
        if !self.title_icon.is_null() {
            unsafe {
                DestroyIcon(self.title_icon);
            }
            self.title_icon = std::ptr::null_mut();
        }
    }
}

fn load_scaled_icon(dpi: u32) -> HICON {
    let px = (18.0 * dpi as f32 / 96.0).round() as i32;
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        LoadImageW(hinst, 1 as *const u16, IMAGE_ICON, px, px, 0) as HICON
    }
}

impl AppState {
    fn add_tray_icon(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        unsafe {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = TRAY_ICON_ID;
            nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            nid.uCallbackMessage = WM_APP_TRAY;
            nid.hIcon = self.title_icon;
            let tip = to_wide_null("ASUS TUF Fan Control");
            let n = tip.len().min(nid.szTip.len());
            nid.szTip[..n].copy_from_slice(&tip[..n]);
            if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
                self.tray_active = true;
            }
        }
    }

    fn remove_tray_icon(&mut self) {
        if !self.tray_active || self.hwnd.is_null() {
            return;
        }
        unsafe {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = TRAY_ICON_ID;
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        self.tray_active = false;
    }

    fn hide_to_tray(&mut self) {
        if !self.tray_active {
            self.add_tray_icon();
        }
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
            SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    fn restore_from_tray(&mut self) {
        unsafe {
            ShowWindow(self.hwnd, SW_SHOW);
            ShowWindow(self.hwnd, SW_RESTORE);
            SetForegroundWindow(self.hwnd);
            InvalidateRect(self.hwnd, std::ptr::null(), 0);
        }
    }

    fn show_tray_menu(&self) {
        unsafe {
            let hmenu = CreatePopupMenu();
            if hmenu.is_null() {
                return;
            }
            let lbl_show = to_wide_null(&self.tr.tray_show_gui);
            let lbl_exit = to_wide_null(&self.tr.tray_exit);
            AppendMenuW(hmenu, MF_STRING, IDM_TRAY_SHOW, lbl_show.as_ptr());
            AppendMenuW(hmenu, MF_STRING, IDM_TRAY_EXIT, lbl_exit.as_ptr());

            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.hwnd);
            TrackPopupMenu(
                hmenu,
                TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                std::ptr::null(),
            );
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            DestroyMenu(hmenu);
        }
    }

    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn save_config(&mut self, notify: bool) {
        self.cfg.sanitize();
        match self.cfg.save(&self.config_path) {
            Ok(()) => {
                if notify {
                    let msg = self.tr.toast_saved.clone();
                    self.set_toast(msg);
                }
            }
            Err(e) => {
                let msg = format!("{}: {e}", self.tr.toast_save_failed);
                self.worker.push_log(&msg);
                self.set_toast(msg);
            }
        }
    }

    fn copy_selected_or_all_logs(&mut self) {
        let content = {
            let guard = self.worker.shared.lock().unwrap();
            if guard.logs.is_empty() {
                String::new()
            } else if let Some((a, b)) = self.log_sel {
                let lo = a.min(b);
                let hi = a.max(b).min(guard.logs.len().saturating_sub(1));
                (lo..=hi)
                    .filter_map(|i| guard.logs.get(i).cloned())
                    .collect::<Vec<_>>()
                    .join("\r\n")
            } else {
                guard.logs.iter().cloned().collect::<Vec<_>>().join("\r\n")
            }
        };
        if !content.is_empty() && copy_to_clipboard(self.hwnd, &content) {
            let msg = self.tr.toast_copied.clone();
            self.set_toast(msg);
            self.request_redraw();
        }
    }

    fn refresh_palette_and_lang(&mut self) {
        self.palette = Palette::resolve(self.cfg.ui.theme);
        if self.loaded_lang != self.cfg.ui.language {
            self.tr = I18n::load(self.cfg.ui.language);
            self.loaded_lang = self.cfg.ui.language;
        }
    }

    fn render(&mut self, screen_dc: HDC, phys_w: i32, phys_h: i32) {
        if phys_w <= 0 || phys_h <= 0 {
            return;
        }
        self.backbuffer.ensure(screen_dc, phys_w, phys_h);
        let hdc = self.backbuffer.hdc;
        if hdc.is_null() {
            return;
        }

        if let Some((_, ts)) = &self.toast {
            if ts.elapsed() > Duration::from_secs(3) {
                self.toast = None;
            }
        }

        let scale = self.scale();
        let w = phys_w as f32 / scale;
        let h = phys_h as f32 / scale;
        let pal = self.palette;

        let mut close_req = false;
        let mut force_exit_req = false;
        let mut hide_to_tray_req = false;
        let mut min_req = false;
        let mut max_toggle_req = false;
        let mut save_cfg_after = false;

        let snap = {
            let guard = self.worker.shared.lock().unwrap();
            guard.snapshot.clone()
        };
        let update_state = self.updater.snapshot();
        if self.apply_after_download {
            if let UpdateState::StagedReady(meta) = &update_state {
                self.apply_after_download = false;
                self.worker.post_preset(self.cfg.hardware.default_preset);
                std::thread::sleep(Duration::from_millis(180));
                if apply_verified_file(std::path::Path::new(&meta.file_path), meta.is_installer).is_ok()
                {
                    unsafe {
                        DestroyWindow(self.hwnd);
                    }
                    return;
                }
            } else if matches!(update_state, UpdateState::Error(_)) {
                self.apply_after_download = false;
            }
        }

        let mut pending_monitor = MonitorAction::None;
        let mut pending_cores = CoresAction::None;
        let mut pending_curve = CurveAction::None;
        let mut pending_settings = SettingsAction::None;

        // If modal is open, temporarily suppress clicks to background widgets
        let saved_clicked = self.input.clicked;
        let saved_down = self.input.mouse_down;
        if self.show_close_modal {
            self.input.clicked = false;
            self.input.mouse_down = false;
        }

        {
            let mut ui = UiCtx {
                hdc,
                gdiplus: &self.gdiplus,
                fonts: &mut self.fonts,
                scale,
                width: w,
                height: h,
                pal,
                input: &mut self.input,
                pending_tooltip: None,
            };

            // Full window background
            ui.fill_rect(RectF::new(0.0, 0.0, w, h), pal.bg_canvas);

            // 1. Unified Custom Title Bar (32px)
            let tb_h = 32.0;
            ui.fill_rect(RectF::new(0.0, 0.0, w, tb_h), pal.bg_titlebar);
            if !self.title_icon.is_null() {
                let icon_px = ui.s(18.0);
                unsafe {
                    DrawIconEx(
                        ui.hdc,
                        ui.s(10.0),
                        ui.s(7.0),
                        self.title_icon,
                        icon_px,
                        icon_px,
                        0,
                        std::ptr::null_mut(),
                        DI_NORMAL,
                    );
                }
            }
            ui.text(
                RectF::new(34.0, 0.0, 200.0, tb_h),
                &self.tr.app_title,
                9,
                false,
                pal.text_secondary,
                TextAlign::Left,
            );

            // Window control buttons (40px each)
            let btn_w = 40.0;
            let close_r = RectF::new(w - btn_w, 0.0, btn_w, tb_h);
            let max_r = RectF::new(w - btn_w * 2.0, 0.0, btn_w, tb_h);
            let min_r = RectF::new(w - btn_w * 3.0, 0.0, btn_w, tb_h);

            // Minimize
            if ui.hovered(min_r) {
                ui.fill_rect(min_r, pal.bg_widget_hover);
            }
            ui.text(
                min_r,
                "—",
                9,
                false,
                if ui.hovered(min_r) {
                    pal.text_primary
                } else {
                    pal.text_secondary
                },
                TextAlign::Center,
            );
            if ui.clicked(min_r) {
                min_req = true;
            }

            // Maximize / Restore
            let is_max = unsafe { IsZoomed(self.hwnd) != 0 };
            if ui.hovered(max_r) {
                ui.fill_rect(max_r, pal.bg_widget_hover);
            }
            ui.text(
                max_r,
                if is_max { "❐" } else { "□" },
                9,
                false,
                if ui.hovered(max_r) {
                    pal.text_primary
                } else {
                    pal.text_secondary
                },
                TextAlign::Center,
            );
            if ui.clicked(max_r) {
                max_toggle_req = true;
            }

            // Close
            let close_hov = ui.hovered(close_r);
            if close_hov {
                ui.fill_rect(close_r, Color::rgb(208, 0, 60));
            }
            ui.text(
                close_r,
                "×",
                11,
                false,
                if close_hov {
                    Color::rgb(255, 255, 255)
                } else {
                    pal.text_secondary
                },
                TextAlign::Center,
            );
            if ui.clicked(close_r) {
                close_req = true;
            }

            // 2. Clean Navigation Strip (36px)
            let nav_y = tb_h;
            let nav_h = 36.0;
            ui.fill_rect(RectF::new(0.0, nav_y, w, nav_h), pal.bg_panel);
            ui.line(0.0, nav_y + nav_h - 1.0, w, nav_y + nav_h - 1.0, pal.border);

            let pages = [
                MainPage::Monitor,
                MainPage::Cores,
                MainPage::Curve,
                MainPage::Settings,
            ];
            let has_update_dot = matches!(
                update_state,
                UpdateState::Available(_) | UpdateState::StagedReady(_)
            );
            for (i, page) in pages.iter().enumerate() {
                let tr_rect = RectF::new(12.0 + i as f32 * 84.0, nav_y + 2.0, 80.0, nav_h - 3.0);
                if ui.underline_tab(tr_rect, page.label(&self.tr), self.page == *page) {
                    self.page = *page;
                }
                if *page == MainPage::Settings && has_update_dot {
                    ui.fill_rect(
                        RectF::new(tr_rect.right() - 12.0, tr_rect.y + 8.0, 6.0, 6.0),
                        pal.accent,
                    );
                }
            }

            // Right mode status badge
            let (status_text, status_color) = if snap.failsafe_active {
                (self.tr.badge_failsafe.as_str(), pal.crit)
            } else {
                match snap.active_mode {
                    ControlMode::FirmwarePreset => {
                        let lbl = match snap.active_preset {
                            FirmwarePreset::Silent => self.tr.badge_fw_silent.as_str(),
                            FirmwarePreset::Balanced => self.tr.badge_fw_balanced.as_str(),
                            FirmwarePreset::Turbo => self.tr.badge_fw_turbo.as_str(),
                        };
                        (lbl, pal.text_secondary)
                    }
                    ControlMode::ManualPwm => (self.tr.badge_manual.as_str(), pal.accent),
                    ControlMode::FanCurve => (self.tr.badge_curve.as_str(), pal.accent),
                    ControlMode::DynamicSchedule => (self.tr.badge_dynamic.as_str(), pal.accent),
                }
            };
            let badge_w = 88.0;
            let badge_h = 22.0;
            let badge_r = RectF::new(
                w - badge_w - 12.0,
                nav_y + (nav_h - badge_h) * 0.5,
                badge_w,
                badge_h,
            );
            let badge_bg = status_color.blend_over(
                pal.bg_panel,
                if pal.is_dark { 0.14 } else { 0.08 },
            );
            ui.fill_rect(badge_r, badge_bg);
            ui.stroke_rect(badge_r, status_color);
            ui.text(badge_r, status_text, 8, false, status_color, TextAlign::Center);

            if let Some((msg, _)) = &self.toast {
                ui.text(
                    RectF::new(badge_r.x - 160.0, nav_y, 150.0, nav_h),
                    msg,
                    8,
                    false,
                    pal.accent,
                    TextAlign::Right,
                );
            } else if let Some(err) = &snap.last_error {
                ui.text(
                    RectF::new(badge_r.x - 210.0, nav_y, 200.0, nav_h),
                    err,
                    8,
                    false,
                    pal.crit,
                    TextAlign::Right,
                );
            }

            // 3. Central Workspace
            let pad = 12.0;
            let content = RectF::new(
                pad,
                nav_y + nav_h + pad,
                (w - pad * 2.0).max(200.0),
                (h - nav_y - nav_h - pad * 2.0).max(200.0),
            );

            match self.page {
                MainPage::Monitor => {
                    let guard = self.worker.shared.lock().unwrap();
                    pending_monitor = render_monitor_view(
                        &mut ui,
                        content,
                        &guard.snapshot,
                        &guard.history,
                        &mut self.cfg,
                        &self.tr,
                    );
                }
                MainPage::Cores => {
                    let guard = self.worker.shared.lock().unwrap();
                    pending_cores = render_cores_view(
                        &mut ui,
                        content,
                        &guard.snapshot,
                        &guard.history,
                        &self.cfg,
                        &mut self.cores_state,
                        &self.tr,
                    );
                }
                MainPage::Curve => {
                    let profile_clone = self.worker.shared.lock().unwrap().smart_profile.clone();
                    pending_curve = render_curve_view(
                        &mut ui,
                        content,
                        &snap,
                        &profile_clone,
                        &mut self.cfg,
                        &mut self.curve_sub_tab,
                        &mut self.curve_channel,
                        &mut self.opt_goal,
                        &mut self.opt_preview,
                        &self.tr,
                    );
                }
                MainPage::Settings => {
                    let guard = self.worker.shared.lock().unwrap();
                    pending_settings = render_settings_view(
                        &mut ui,
                        content,
                        &mut self.settings_tab,
                        &mut self.cfg,
                        &self.config_path,
                        &guard.snapshot,
                        &update_state,
                        &guard.logs,
                        &mut self.log_scroll,
                        &mut self.log_sel,
                        &mut self.about_scroll,
                        &self.tr,
                    );
                }
            }

            // Render any hovered `?` help tooltip on top of everything
            ui.render_pending_tooltip();

            // Render Close Confirmation Modal on top if open
            if self.show_close_modal {
                ui.input.clicked = saved_clicked;
                ui.input.mouse_down = saved_down;

                // Subtle dimmed scrim over the window
                let scrim = if pal.is_dark {
                    Color::rgba(0, 0, 0, 150)
                } else {
                    Color::rgba(20, 22, 26, 110)
                };
                let full_pts = [
                    crate::ui::canvas::PointF { x: 0.0, y: 0.0 },
                    crate::ui::canvas::PointF { x: ui.sf(w), y: 0.0 },
                    crate::ui::canvas::PointF { x: ui.sf(w), y: ui.sf(h) },
                    crate::ui::canvas::PointF { x: 0.0, y: ui.sf(h) },
                ];
                ui.gdiplus.with_graphics(ui.hdc, |gp, g| {
                    gp.fill_polygon_aa(g, &full_pts, scrim);
                });

                let mw = 390.0;
                let mh = 176.0;
                let mr = RectF::new((w - mw) * 0.5, (h - mh) * 0.5, mw, mh);
                ui.fill_rect(mr, pal.bg_panel);
                ui.stroke_rect(mr, pal.accent);

                let mi = mr.inset(18.0);
                ui.draw_section_heading(mi.x, mi.y, &self.tr.dlg_close_title);
                ui.text(
                    RectF::new(mi.x, mi.y + 30.0, mi.w, 34.0),
                    &self.tr.dlg_close_msg,
                    9,
                    false,
                    pal.text_secondary,
                    TextAlign::Left,
                );

                ui.checkbox(
                    RectF::new(mi.x, mi.y + 72.0, 160.0, 24.0),
                    &self.tr.dlg_dont_ask,
                    &mut self.modal_dont_ask,
                );

                let by = mi.bottom() - 28.0;
                let cancel_r = RectF::new(mi.right() - 68.0, by, 68.0, 28.0);
                let exit_r = RectF::new(cancel_r.x - 88.0, by, 80.0, 28.0);
                let min_r = RectF::new(exit_r.x - 134.0, by, 126.0, 28.0);

                if ui.button(min_r, &self.tr.dlg_btn_minimize, true, Some(pal.accent)) {
                    if self.modal_dont_ask {
                        self.cfg.ui.close_action = CloseAction::Minimize;
                        save_cfg_after = true;
                    }
                    self.show_close_modal = false;
                    hide_to_tray_req = true;
                }
                if ui.button(exit_r, &self.tr.dlg_btn_exit, false, None) {
                    if self.modal_dont_ask {
                        self.cfg.ui.close_action = CloseAction::Exit;
                        save_cfg_after = true;
                    }
                    self.show_close_modal = false;
                    force_exit_req = true;
                }
                if ui.button(cancel_r, &self.tr.dlg_btn_cancel, false, None) {
                    self.show_close_modal = false;
                }
            }

            // Crisp 1px outer border
            ui.stroke_rect(RectF::new(0.0, 0.0, w, h), pal.border_strong);
        }

        // Reset one-shot input flags after frame
        self.input.clicked = false;
        self.input.released = false;
        self.input.wheel_delta = 0.0;

        // Blit double-buffered backbuffer to screen
        unsafe {
            BitBlt(screen_dc, 0, 0, phys_w, phys_h, hdc, 0, 0, SRCCOPY);
        }

        // Dispatch actions
        match pending_monitor {
            MonitorAction::None => {}
            MonitorAction::SelectPreset(p) => {
                self.worker.post_preset(p);
                self.save_config(false);
            }
            MonitorAction::SetManual { cpu, gpu } => {
                self.worker.post_manual(cpu, gpu);
                self.save_config(false);
            }
            MonitorAction::ActivateCurve => {
                self.worker.post_curve_mode();
            }
            MonitorAction::ActivateDynamic(prof) => {
                self.cfg.hardware.dynamic_profile = prof;
                self.worker.post_dynamic_mode(prof);
                self.save_config(false);
            }
            MonitorAction::ApplyCurvePreset(pts) => {
                if self.cfg.curve.separate_cpu_gpu {
                    self.cfg.curve.cpu_points = pts.clone();
                    self.cfg.curve.gpu_points = pts;
                } else {
                    self.cfg.curve.points = pts;
                }
                self.worker.post_config(self.cfg.clone(), true);
                self.save_config(true);
            }
            MonitorAction::SetHistorySeconds(secs) => {
                self.cfg.acquisition.history_seconds = secs;
                self.worker.post_config(self.cfg.clone(), false);
                self.save_config(false);
            }
            MonitorAction::ClearHistory => {
                self.worker.clear_history();
            }
            MonitorAction::JumpToCurveEditor => {
                self.page = MainPage::Curve;
                self.request_redraw();
            }
            MonitorAction::SaveConfig => {
                self.save_config(false);
            }
        }

        match pending_cores {
            CoresAction::None => {}
            CoresAction::SetHistorySeconds(secs) => {
                self.cfg.acquisition.history_seconds = secs;
                self.worker.post_config(self.cfg.clone(), false);
                self.save_config(false);
            }
        }

        match pending_curve {
            CurveAction::None => {}
            CurveAction::ApplyAndSave => {
                self.worker.post_config(self.cfg.clone(), true);
                self.save_config(true);
            }
            CurveAction::ActivateCurveMode => {
                self.worker.post_config(self.cfg.clone(), true);
                self.worker.post_curve_mode();
                self.save_config(false);
            }
            CurveAction::StartCalibration => {
                self.worker.post_start_calibration();
                self.request_redraw();
            }
            CurveAction::CancelCalibration => {
                self.worker.post_cancel_calibration();
                self.request_redraw();
            }
            CurveAction::ResetThermalLearning => {
                self.worker.post_reset_thermal_learning();
                self.opt_preview = None;
                self.request_redraw();
            }
            CurveAction::ApplyOptimized {
                cpu_points,
                gpu_points,
            } => {
                if self.cfg.curve.separate_cpu_gpu {
                    self.cfg.curve.cpu_points = cpu_points;
                    if let Some(gp) = gpu_points {
                        self.cfg.curve.gpu_points = gp;
                    }
                } else {
                    self.cfg.curve.points = cpu_points;
                }
                self.worker.post_config(self.cfg.clone(), true);
                self.save_config(false);
                let msg = self.tr.toast_opt_applied.clone();
                self.worker.push_log(&msg);
                self.set_toast(msg);
                self.request_redraw();
            }
        }

        match pending_settings {
            SettingsAction::None => {}
            SettingsAction::ConfigChanged { force_curve } => {
                self.cfg.sanitize();
                self.refresh_palette_and_lang();
                self.worker.post_config(self.cfg.clone(), force_curve);
                self.save_config(false);
                self.request_redraw();
            }
            SettingsAction::SaveNow => {
                self.save_config(true);
                self.request_redraw();
            }
            SettingsAction::ReloadFromDisk => {
                self.cfg = AppConfig::load_or_default(&self.config_path);
                self.refresh_palette_and_lang();
                self.worker.post_config(self.cfg.clone(), true);
                let msg = self.tr.toast_reloaded.clone();
                self.set_toast(msg);
                self.request_redraw();
            }
            SettingsAction::ResetDefaults => {
                self.cfg = AppConfig::default();
                self.refresh_palette_and_lang();
                self.worker.post_config(self.cfg.clone(), true);
                self.save_config(true);
                self.request_redraw();
            }
            SettingsAction::CopyLogs => {
                self.copy_selected_or_all_logs();
            }
            SettingsAction::ExportLogs => {
                if let Some(path) = save_log_file_dialog(self.hwnd, "ASUS_TUF_Fan_Control.log") {
                    let content = {
                        let guard = self.worker.shared.lock().unwrap();
                        guard.logs.iter().cloned().collect::<Vec<_>>().join("\r\n")
                    };
                    match std::fs::write(&path, content) {
                        Ok(()) => {
                            self.worker.push_log(format!("日志已导出: {}", path.display()));
                            let msg = self.tr.toast_exported.clone();
                            self.set_toast(msg);
                        }
                        Err(e) => {
                            let msg = format!("{}: {e}", self.tr.toast_export_failed);
                            self.worker.push_log(&msg);
                            self.set_toast(msg);
                        }
                    }
                    self.request_redraw();
                }
            }
            SettingsAction::ClearLogs => {
                if let Ok(mut guard) = self.worker.shared.lock() {
                    guard.logs.clear();
                }
                self.log_sel = None;
                self.request_redraw();
            }
            SettingsAction::ToggleAutoStart(enable) => {
                match set_autostart_enabled(enable) {
                    Ok(()) => {
                        self.worker.push_log(if enable {
                            "开机自启已启用 (Task Scheduler)"
                        } else {
                            "开机自启已关闭 (Task Scheduler)"
                        });
                        self.save_config(true);
                    }
                    Err(e) => {
                        self.cfg.hardware.auto_start = !enable;
                        let msg = format!("{}: {e}", self.tr.toast_save_failed);
                        self.worker.push_log(format!("开机自启设置失败: {e}"));
                        self.set_toast(msg);
                    }
                }
                self.request_redraw();
            }
            SettingsAction::OpenUrl(url) => {
                open_url(self.hwnd, url);
            }
            SettingsAction::CheckForUpdate => {
                let hwnd_num = self.hwnd as usize;
                self.updater.check_async(
                    self.cfg.hardware.auto_update_enabled,
                    0,
                    move || unsafe {
                        windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                            hwnd_num as *mut _,
                            WM_APP_TELEMETRY,
                            0,
                            0,
                        );
                    },
                );
                self.request_redraw();
            }
            SettingsAction::DownloadUpdateNow(info) => {
                self.apply_after_download = true;
                let hwnd_num = self.hwnd as usize;
                self.updater.download_and_stage_async(info, move || unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                        hwnd_num as *mut _,
                        WM_APP_TELEMETRY,
                        0,
                        0,
                    );
                });
                self.request_redraw();
            }
            SettingsAction::ApplyStagedNow(meta) => {
                self.worker.post_preset(self.cfg.hardware.default_preset);
                std::thread::sleep(Duration::from_millis(180));
                match apply_verified_file(std::path::Path::new(&meta.file_path), meta.is_installer)
                {
                    Ok(()) => {
                        force_exit_req = true;
                    }
                    Err(e) => {
                        self.worker.push_log(format!("应用更新失败: {e}"));
                        self.set_toast(e);
                        self.request_redraw();
                    }
                }
            }
        }

        if save_cfg_after {
            self.save_config(false);
        }

        if force_exit_req {
            self.remove_tray_icon();
            unsafe {
                DestroyWindow(self.hwnd);
            }
        } else if hide_to_tray_req {
            self.hide_to_tray();
        } else if close_req {
            match self.cfg.ui.close_action {
                CloseAction::Ask => {
                    self.show_close_modal = true;
                    self.modal_dont_ask = false;
                    self.request_redraw();
                }
                CloseAction::Minimize => {
                    self.hide_to_tray();
                }
                CloseAction::Exit => {
                    self.remove_tray_icon();
                    unsafe {
                        DestroyWindow(self.hwnd);
                    }
                }
            }
        } else if min_req {
            unsafe {
                ShowWindow(self.hwnd, SW_MINIMIZE);
            }
        } else if max_toggle_req {
            unsafe {
                let zoomed = IsZoomed(self.hwnd) != 0;
                ShowWindow(self.hwnd, if zoomed { SW_RESTORE } else { SW_MAXIMIZE });
            }
        }
    }

    fn request_redraw(&self) {
        if !self.hwnd.is_null() {
            unsafe {
                InvalidateRect(self.hwnd, std::ptr::null(), 0);
            }
        }
    }
}

pub fn run_native_window(cfg: AppConfig, config_path: PathBuf, mock_mode: bool) {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let class_name = to_wide_null("TufFanControlNativeClass");
    let title = to_wide_null("ASUS TUF Fan Control");

    let hicon_big = unsafe {
        LoadImageW(hinstance, 1 as *const u16, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE) as HICON
    };
    let hicon_sm = load_scaled_icon(96);

    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: hicon_big,
        hCursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) },
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: hicon_sm,
    };

    unsafe {
        RegisterClassExW(&wc);
    }

    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let init_w = 740;
    let init_h = 640;
    let x = ((screen_w - init_w) / 2).max(40);
    let y = ((screen_h - init_h) / 2).max(40);

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU,
            x,
            y,
            init_w,
            init_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        )
    };

    if hwnd.is_null() {
        return;
    }

    // Register AppUserModelID + RelaunchCommand so Windows Explorer enables "Pin to taskbar"
    // even when running elevated as NT AUTHORITY\SYSTEM.
    set_window_taskbar_identity(hwnd);

    let dpi = unsafe { GetDpiForWindow(hwnd).max(96) };
    // Scale initial window size for HiDPI displays
    if dpi != 96 {
        let sw = (init_w as f32 * dpi as f32 / 96.0).round() as i32;
        let sh = (init_h as f32 * dpi as f32 / 96.0).round() as i32;
        let sx = ((screen_w - sw) / 2).max(20);
        let sy = ((screen_h - sh) / 2).max(20);
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                sx,
                sy,
                sw,
                sh,
                0,
            );
        }
    }

    let mut cfg = cfg;
    if !mock_mode {
        cfg.hardware.auto_start = is_autostart_enabled();
    }

    let palette = Palette::resolve(cfg.ui.theme);
    let loaded_lang = cfg.ui.language;
    let tr = I18n::load(loaded_lang);
    let worker = HardwareWorker::start(cfg.clone(), mock_mode);
    worker.attach_hwnd(hwnd as usize);

    let updater = UpdateManager::new();
    if !mock_mode && cfg.hardware.check_updates_on_startup {
        let hwnd_num = hwnd as usize;
        updater.check_async(cfg.hardware.auto_update_enabled, 10, move || unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd_num as *mut _,
                WM_APP_TELEMETRY,
                0,
                0,
            );
        });
    }

    let state = Box::new(AppState {
        hwnd,
        worker,
        updater,
        apply_after_download: false,
        cfg,
        config_path,
        tr,
        loaded_lang,
        page: MainPage::Monitor,
        cores_state: CoresViewState::default(),
        settings_tab: SettingsTab::AppearanceChart,
        curve_sub_tab: CurveSubTab::Editor,
        curve_channel: 0,
        opt_goal: OptimizationGoal::Balanced,
        opt_preview: None,
        log_scroll: 0,
        log_sel: None,
        about_scroll: 0,
        show_close_modal: false,
        modal_dont_ask: false,
        palette,
        gdiplus: GdiPlus::init(),
        fonts: FontCache::new(dpi),
        backbuffer: BackBuffer::new(),
        input: InputState::default(),
        dpi,
        title_icon: load_scaled_icon(dpi),
        tray_active: false,
        taskbar_created_msg: unsafe {
            RegisterWindowMessageW(to_wide_null("TaskbarCreated").as_ptr())
        },
        toast: None,
    });

    let state_ptr = Box::into_raw(state);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        (*state_ptr).add_tray_icon();
        ShowWindow(hwnd, SW_SHOW);
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    unsafe {
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Drop AppState cleanly (stops worker thread & restores EC auto)
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
        if !ptr.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
        }
    }
}

unsafe fn get_state(hwnd: HWND) -> Option<&'static mut AppState> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    if ptr.is_null() {
        None
    } else {
        Some(&mut *ptr)
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCCALCSIZE => {
            // Remove standard Windows frame/white title bar completely
            0
        }
        WM_ERASEBKGND => 1,
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam as *mut MINMAXINFO);
            let scale = get_state(hwnd).map(|s| s.scale()).unwrap_or(1.0);
            mmi.ptMinTrackSize.x = (640.0 * scale).round() as i32;
            mmi.ptMinTrackSize.y = (540.0 * scale).round() as i32;
            0
        }
        WM_NCHITTEST => {
            let Some(st) = get_state(hwnd) else {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            };
            let sx = (lparam & 0xFFFF) as i16 as i32;
            let sy = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT { x: sx, y: sy };
            ScreenToClient(hwnd, &mut pt);

            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);

            let border = (5.0 * st.scale()).round() as i32;
            let left = pt.x < border;
            let right = pt.x >= rc.right - border;
            let top = pt.y < border;
            let bottom = pt.y >= rc.bottom - border;

            if IsZoomed(hwnd) == 0 {
                match (left, right, top, bottom) {
                    (true, _, true, _) => return HTTOPLEFT as isize,
                    (_, true, true, _) => return HTTOPRIGHT as isize,
                    (true, _, _, true) => return HTBOTTOMLEFT as isize,
                    (_, true, _, true) => return HTBOTTOMRIGHT as isize,
                    (true, _, _, _) => return HTLEFT as isize,
                    (_, true, _, _) => return HTRIGHT as isize,
                    (_, _, true, _) => return HTTOP as isize,
                    (_, _, _, true) => return HTBOTTOM as isize,
                    _ => {}
                }
            }

            let tb_px = (32.0 * st.scale()).round() as i32;
            let btns_px = (120.0 * st.scale()).round() as i32;
            if pt.y < tb_px && pt.x < rc.right - btns_px {
                return HTCAPTION as isize;
            }
            HTCLIENT as isize
        }
        WM_DPICHANGED => {
            if let Some(st) = get_state(hwnd) {
                let new_dpi = (wparam & 0xFFFF) as u32;
                st.dpi = new_dpi.max(96);
                st.fonts.set_dpi(st.dpi);
                if !st.title_icon.is_null() {
                    DestroyIcon(st.title_icon);
                }
                st.title_icon = load_scaled_icon(st.dpi);
                let suggested = &*(lparam as *const RECT);
                windows_sys::Win32::UI::WindowsAndMessaging::SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    0,
                );
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_SETTINGCHANGE => {
            if let Some(st) = get_state(hwnd) {
                st.refresh_palette_and_lang();
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_SIZE => {
            if wparam as u32 == SIZE_MINIMIZED {
                // Trim working set when minimized for ultra-low background RAM
                SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
            } else {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_MOUSEMOVE => {
            if let Some(st) = get_state(hwnd) {
                let x = (lparam & 0xFFFF) as i16 as f32 / st.scale();
                let y = ((lparam >> 16) & 0xFFFF) as i16 as f32 / st.scale();
                st.input.mouse_x = x;
                st.input.mouse_y = y;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONDOWN => {
            if let Some(st) = get_state(hwnd) {
                let x = (lparam & 0xFFFF) as i16 as f32 / st.scale();
                let y = ((lparam >> 16) & 0xFFFF) as i16 as f32 / st.scale();
                st.input.mouse_x = x;
                st.input.mouse_y = y;
                st.input.mouse_down = true;
                st.input.clicked = true;
                SetCapture(hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            if let Some(st) = get_state(hwnd) {
                let x = (lparam & 0xFFFF) as i16 as f32 / st.scale();
                let y = ((lparam >> 16) & 0xFFFF) as i16 as f32 / st.scale();
                st.input.mouse_x = x;
                st.input.mouse_y = y;
                st.input.mouse_down = false;
                st.input.released = true;
                st.input.active_id = None;
                ReleaseCapture();
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_MOUSEWHEEL => {
            if let Some(st) = get_state(hwnd) {
                let delta = ((wparam >> 16) & 0xFFFF) as i16 as f32 / 120.0;
                st.input.wheel_delta = delta;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_KEYDOWN => {
            if let Some(st) = get_state(hwnd) {
                let ctrl = GetKeyState(0x11) < 0; // VK_CONTROL
                if wparam == 0x1B && st.show_close_modal {
                    // VK_ESCAPE closes modal
                    st.show_close_modal = false;
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                } else if ctrl && wparam == 0x43 && st.page == MainPage::Settings && st.settings_tab == SettingsTab::ConfigDiag {
                    // Ctrl+C copies selected or all logs
                    st.copy_selected_or_all_logs();
                } else if ctrl && wparam == 0x41 && st.page == MainPage::Settings && st.settings_tab == SettingsTab::ConfigDiag {
                    // Ctrl+A selects all logs
                    let len = st.worker.shared.lock().unwrap().logs.len();
                    if len > 0 {
                        st.log_sel = Some((0, len - 1));
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                }
            }
            0
        }
        WM_APP_TELEMETRY => {
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_APP_TRAY => {
            if let Some(st) = get_state(hwnd) {
                let ev = (lparam as u32) & 0xFFFF;
                if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                    st.restore_from_tray();
                } else if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                    st.show_tray_menu();
                }
            }
            0
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            if let Some(st) = get_state(hwnd) {
                if id == IDM_TRAY_SHOW {
                    st.restore_from_tray();
                } else if id == IDM_TRAY_EXIT {
                    st.remove_tray_icon();
                    DestroyWindow(hwnd);
                }
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(st) = get_state(hwnd) {
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                st.render(hdc, rc.right - rc.left, rc.bottom - rc.top);
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_DESTROY => {
            if let Some(st) = get_state(hwnd) {
                st.remove_tray_icon();
            }
            PostQuitMessage(0);
            0
        }
        _ => {
            if let Some(st) = get_state(hwnd) {
                if st.taskbar_created_msg != 0 && msg == st.taskbar_created_msg {
                    st.tray_active = false;
                    st.add_tray_icon();
                    return 0;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}
