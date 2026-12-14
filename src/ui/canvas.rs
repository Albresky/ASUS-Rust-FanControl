use std::collections::HashMap;
use std::ffi::{c_void, CString};

use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, FillRect, FrameRect,
    LineTo, MoveToEx, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS,
    DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FW_BOLD, FW_NORMAL,
    HDC, HFONT, OUT_DEFAULT_PRECIS, PS_SOLID, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::hardware::resources::to_wide_null;
use crate::ui::theme::{Color, Palette};

#[derive(Debug, Clone, Copy, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn inset(self, pad: f32) -> Self {
        Self::new(
            self.x + pad,
            self.y + pad,
            (self.w - pad * 2.0).max(0.0),
            (self.h - pad * 2.0).max(0.0),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[repr(C)]
struct GdiplusStartupInput {
    version: u32,
    debug_event_callback: *mut c_void,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PointF {
    pub x: f32,
    pub y: f32,
}

type FnGdiplusStartup =
    unsafe extern "system" fn(*mut usize, *const GdiplusStartupInput, *mut c_void) -> i32;
type FnGdiplusShutdown = unsafe extern "system" fn(usize);
type FnCreateFromHdc = unsafe extern "system" fn(HDC, *mut *mut c_void) -> i32;
type FnDeleteGraphics = unsafe extern "system" fn(*mut c_void) -> i32;
type FnSetSmoothingMode = unsafe extern "system" fn(*mut c_void, i32) -> i32;
type FnCreatePen1 = unsafe extern "system" fn(u32, f32, i32, *mut *mut c_void) -> i32;
type FnSetPenDashStyle = unsafe extern "system" fn(*mut c_void, i32) -> i32;
type FnDeletePen = unsafe extern "system" fn(*mut c_void) -> i32;
type FnDrawLine = unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32;
type FnDrawLines = unsafe extern "system" fn(*mut c_void, *mut c_void, *const PointF, i32) -> i32;
type FnDrawPolygon =
    unsafe extern "system" fn(*mut c_void, *mut c_void, *const PointF, i32) -> i32;
type FnCreateSolidFill = unsafe extern "system" fn(u32, *mut *mut c_void) -> i32;
type FnDeleteBrush = unsafe extern "system" fn(*mut c_void) -> i32;
type FnFillPolygon =
    unsafe extern "system" fn(*mut c_void, *mut c_void, *const PointF, i32, i32) -> i32;
type FnFillEllipse =
    unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32;
type FnDrawEllipse =
    unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32;

pub struct GdiPlus {
    hmod: HMODULE,
    token: usize,
    shutdown: Option<FnGdiplusShutdown>,
    create_from_hdc: Option<FnCreateFromHdc>,
    delete_graphics: Option<FnDeleteGraphics>,
    set_smoothing: Option<FnSetSmoothingMode>,
    create_pen: Option<FnCreatePen1>,
    set_dash: Option<FnSetPenDashStyle>,
    delete_pen: Option<FnDeletePen>,
    draw_line: Option<FnDrawLine>,
    draw_lines: Option<FnDrawLines>,
    draw_polygon: Option<FnDrawPolygon>,
    draw_ellipse: Option<FnDrawEllipse>,
    create_brush: Option<FnCreateSolidFill>,
    delete_brush: Option<FnDeleteBrush>,
    fill_polygon: Option<FnFillPolygon>,
    fill_ellipse: Option<FnFillEllipse>,
}

unsafe fn load_sym<T: Copy>(hmod: HMODULE, name: &str) -> Option<T> {
    let cname = CString::new(name).ok()?;
    let proc = GetProcAddress(hmod, cname.as_ptr() as *const u8)?;
    let addr = proc as usize;
    Some(std::mem::transmute_copy(&addr))
}

impl GdiPlus {
    pub fn init() -> Self {
        let mut gp = Self {
            hmod: std::ptr::null_mut(),
            token: 0,
            shutdown: None,
            create_from_hdc: None,
            delete_graphics: None,
            set_smoothing: None,
            create_pen: None,
            set_dash: None,
            delete_pen: None,
            draw_line: None,
            draw_lines: None,
            draw_polygon: None,
            draw_ellipse: None,
            create_brush: None,
            delete_brush: None,
            fill_polygon: None,
            fill_ellipse: None,
        };
        let wide = to_wide_null("gdiplus.dll");
        let hmod = unsafe { LoadLibraryW(wide.as_ptr()) };
        if hmod.is_null() {
            return gp;
        }
        gp.hmod = hmod;
        unsafe {
            let startup: Option<FnGdiplusStartup> = load_sym(hmod, "GdiplusStartup");
            gp.shutdown = load_sym(hmod, "GdiplusShutdown");
            gp.create_from_hdc = load_sym(hmod, "GdipCreateFromHDC");
            gp.delete_graphics = load_sym(hmod, "GdipDeleteGraphics");
            gp.set_smoothing = load_sym(hmod, "GdipSetSmoothingMode");
            gp.create_pen = load_sym(hmod, "GdipCreatePen1");
            gp.set_dash = load_sym(hmod, "GdipSetPenDashStyle");
            gp.delete_pen = load_sym(hmod, "GdipDeletePen");
            gp.draw_line = load_sym(hmod, "GdipDrawLine");
            gp.draw_lines = load_sym(hmod, "GdipDrawLines");
            gp.draw_polygon = load_sym(hmod, "GdipDrawPolygon");
            gp.draw_ellipse = load_sym(hmod, "GdipDrawEllipse");
            gp.create_brush = load_sym(hmod, "GdipCreateSolidFill");
            gp.delete_brush = load_sym(hmod, "GdipDeleteBrush");
            gp.fill_polygon = load_sym(hmod, "GdipFillPolygon");
            gp.fill_ellipse = load_sym(hmod, "GdipFillEllipse");

            if let Some(st) = startup {
                let input = GdiplusStartupInput {
                    version: 1,
                    debug_event_callback: std::ptr::null_mut(),
                    suppress_background_thread: 0,
                    suppress_external_codecs: 0,
                };
                st(&mut gp.token, &input, std::ptr::null_mut());
            }
        }
        gp
    }

    pub fn with_graphics<F: FnOnce(&GdiPlus, *mut c_void)>(&self, hdc: HDC, f: F) {
        if self.token == 0 {
            return;
        }
        let (Some(create), Some(del), Some(smooth)) =
            (self.create_from_hdc, self.delete_graphics, self.set_smoothing)
        else {
            return;
        };
        let mut g: *mut c_void = std::ptr::null_mut();
        unsafe {
            if create(hdc, &mut g) == 0 && !g.is_null() {
                smooth(g, 4); // SmoothingModeAntiAlias
                f(self, g);
                del(g);
            }
        }
    }

    pub fn draw_line_aa(
        &self,
        g: *mut c_void,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        color: Color,
        width: f32,
        dash: i32,
    ) {
        let (Some(cpen), Some(dpen), Some(dl)) = (self.create_pen, self.delete_pen, self.draw_line)
        else {
            return;
        };
        let mut pen: *mut c_void = std::ptr::null_mut();
        unsafe {
            if cpen(color.argb(), width, 2, &mut pen) == 0 && !pen.is_null() {
                if dash != 0 {
                    if let Some(sd) = self.set_dash {
                        sd(pen, dash);
                    }
                }
                dl(g, pen, x1, y1, x2, y2);
                dpen(pen);
            }
        }
    }

    pub fn draw_lines_aa(&self, g: *mut c_void, pts: &[PointF], color: Color, width: f32) {
        if pts.len() < 2 {
            return;
        }
        let (Some(cpen), Some(dpen), Some(dl)) = (self.create_pen, self.delete_pen, self.draw_lines)
        else {
            return;
        };
        let mut pen: *mut c_void = std::ptr::null_mut();
        unsafe {
            if cpen(color.argb(), width, 2, &mut pen) == 0 && !pen.is_null() {
                dl(g, pen, pts.as_ptr(), pts.len() as i32);
                dpen(pen);
            }
        }
    }

    pub fn draw_polygon_aa(&self, g: *mut c_void, pts: &[PointF], color: Color, width: f32) {
        if pts.len() < 3 {
            return;
        }
        let (Some(cpen), Some(dpen), Some(dp)) =
            (self.create_pen, self.delete_pen, self.draw_polygon)
        else {
            return;
        };
        let mut pen: *mut c_void = std::ptr::null_mut();
        unsafe {
            if cpen(color.argb(), width, 2, &mut pen) == 0 && !pen.is_null() {
                dp(g, pen, pts.as_ptr(), pts.len() as i32);
                dpen(pen);
            }
        }
    }

    pub fn fill_polygon_aa(&self, g: *mut c_void, pts: &[PointF], color: Color) {
        if pts.len() < 3 {
            return;
        }
        let (Some(cb), Some(db), Some(fp)) =
            (self.create_brush, self.delete_brush, self.fill_polygon)
        else {
            return;
        };
        let mut brush: *mut c_void = std::ptr::null_mut();
        unsafe {
            if cb(color.argb(), &mut brush) == 0 && !brush.is_null() {
                fp(g, brush, pts.as_ptr(), pts.len() as i32, 0);
                db(brush);
            }
        }
    }

    pub fn fill_circle_aa(&self, g: *mut c_void, cx: f32, cy: f32, r: f32, color: Color) {
        let (Some(cb), Some(db), Some(fe)) =
            (self.create_brush, self.delete_brush, self.fill_ellipse)
        else {
            return;
        };
        let mut brush: *mut c_void = std::ptr::null_mut();
        unsafe {
            if cb(color.argb(), &mut brush) == 0 && !brush.is_null() {
                fe(g, brush, cx - r, cy - r, r * 2.0, r * 2.0);
                db(brush);
            }
        }
    }

    pub fn draw_circle_aa(
        &self,
        g: *mut c_void,
        cx: f32,
        cy: f32,
        r: f32,
        color: Color,
        width: f32,
    ) {
        let (Some(cp), Some(dp), Some(de)) = (self.create_pen, self.delete_pen, self.draw_ellipse)
        else {
            return;
        };
        let mut pen: *mut c_void = std::ptr::null_mut();
        unsafe {
            if cp(color.argb(), width, 2, &mut pen) == 0 && !pen.is_null() {
                de(g, pen, cx - r, cy - r, r * 2.0, r * 2.0);
                dp(pen);
            }
        }
    }
}

impl Drop for GdiPlus {
    fn drop(&mut self) {
        if self.token != 0 {
            if let Some(sh) = self.shutdown {
                unsafe {
                    sh(self.token);
                }
            }
            self.token = 0;
        }
        if !self.hmod.is_null() {
            unsafe {
                FreeLibrary(self.hmod);
            }
            self.hmod = std::ptr::null_mut();
        }
    }
}

pub struct FontCache {
    dpi: u32,
    fonts: HashMap<(u16, bool), HFONT>,
}

impl FontCache {
    pub fn new(dpi: u32) -> Self {
        Self {
            dpi: dpi.max(96),
            fonts: HashMap::new(),
        }
    }

    pub fn set_dpi(&mut self, dpi: u32) {
        let d = dpi.max(96);
        if d != self.dpi {
            self.clear();
            self.dpi = d;
        }
    }

    pub fn get(&mut self, size_pt: u16, bold: bool) -> HFONT {
        if let Some(&f) = self.fonts.get(&(size_pt, bold)) {
            return f;
        }
        let px = -((size_pt as f32 * self.dpi as f32 / 72.0).round() as i32);
        let face = to_wide_null("Microsoft YaHei UI");
        let font = unsafe {
            CreateFontW(
                px,
                0,
                0,
                0,
                if bold { FW_BOLD as i32 } else { FW_NORMAL as i32 },
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32,
                DEFAULT_PITCH as u32,
                face.as_ptr(),
            )
        };
        self.fonts.insert((size_pt, bold), font);
        font
    }

    fn clear(&mut self) {
        for (_, f) in self.fonts.drain() {
            if !f.is_null() {
                unsafe {
                    DeleteObject(f as *mut _);
                }
            }
        }
    }
}

impl Drop for FontCache {
    fn drop(&mut self) {
        self.clear();
    }
}

#[derive(Debug, Default, Clone)]
pub struct InputState {
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub mouse_down: bool,
    pub clicked: bool,
    pub released: bool,
    pub active_id: Option<u32>,
    pub wheel_delta: f32,
}

/// Lightweight immediate-mode Win32/GDI+ drawing & interaction context.
#[allow(dead_code)]
pub struct UiCtx<'a> {
    pub hdc: HDC,
    pub gdiplus: &'a GdiPlus,
    pub fonts: &'a mut FontCache,
    pub scale: f32,
    pub width: f32,
    pub height: f32,
    pub pal: Palette,
    pub input: &'a mut InputState,
    pub pending_tooltip: Option<(f32, f32, String)>,
}

impl<'a> UiCtx<'a> {
    pub fn s(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    pub fn sf(&self, v: f32) -> f32 {
        v * self.scale
    }

    fn to_rect(&self, r: RectF) -> RECT {
        RECT {
            left: self.s(r.x),
            top: self.s(r.y),
            right: self.s(r.right()),
            bottom: self.s(r.bottom()),
        }
    }

    pub fn fill_rect(&self, r: RectF, color: Color) {
        let rc = self.to_rect(r);
        unsafe {
            let br = CreateSolidBrush(color.colorref());
            FillRect(self.hdc, &rc, br);
            DeleteObject(br as *mut _);
        }
    }

    pub fn stroke_rect(&self, r: RectF, color: Color) {
        let rc = self.to_rect(r);
        unsafe {
            let br = CreateSolidBrush(color.colorref());
            FrameRect(self.hdc, &rc, br);
            DeleteObject(br as *mut _);
        }
    }

    pub fn panel(&self, r: RectF) {
        self.fill_rect(r, self.pal.bg_panel);
        self.stroke_rect(r, self.pal.border);
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: Color) {
        unsafe {
            let pen = CreatePen(PS_SOLID as i32, 1, color.colorref());
            let old = SelectObject(self.hdc, pen as *mut _);
            MoveToEx(self.hdc, self.s(x1), self.s(y1), std::ptr::null_mut());
            LineTo(self.hdc, self.s(x2), self.s(y2));
            SelectObject(self.hdc, old);
            DeleteObject(pen as *mut _);
        }
    }

    pub fn text(
        &mut self,
        r: RectF,
        s: &str,
        size_pt: u16,
        bold: bool,
        color: Color,
        align: TextAlign,
    ) {
        let font = self.fonts.get(size_pt, bold);
        let wide: Vec<u16> = s.encode_utf16().collect();
        let mut rc = self.to_rect(r);
        let flags = DT_SINGLELINE
            | DT_VCENTER
            | DT_NOPREFIX
            | DT_END_ELLIPSIS
            | match align {
                TextAlign::Left => DT_LEFT,
                TextAlign::Center => DT_CENTER,
                TextAlign::Right => DT_RIGHT,
            };
        unsafe {
            let old = SelectObject(self.hdc, font as *mut _);
            SetBkMode(self.hdc, TRANSPARENT as i32);
            SetTextColor(self.hdc, color.colorref());
            DrawTextW(self.hdc, wide.as_ptr(), wide.len() as i32, &mut rc, flags);
            SelectObject(self.hdc, old);
        }
    }

    pub fn measure_text_w(&mut self, s: &str, size_pt: u16, bold: bool) -> f32 {
        let font = self.fonts.get(size_pt, bold);
        let wide: Vec<u16> = s.encode_utf16().collect();
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            let old = SelectObject(self.hdc, font as *mut _);
            DrawTextW(
                self.hdc,
                wide.as_ptr(),
                wide.len() as i32,
                &mut rc,
                DT_SINGLELINE | DT_NOPREFIX | DT_CALCRECT,
            );
            SelectObject(self.hdc, old);
        }
        (rc.right - rc.left) as f32 / self.scale
    }

    pub fn draw_slash_motif(&self, x: f32, y: f32, color: Color) {
        self.gdiplus.with_graphics(self.hdc, |gp, g| {
            for i in 0..3 {
                let ox = x + (i as f32) * 4.5;
                gp.draw_line_aa(
                    g,
                    self.sf(ox),
                    self.sf(y + 1.0),
                    self.sf(ox + 3.0),
                    self.sf(y + 9.0),
                    color,
                    self.sf(1.8),
                    0,
                );
            }
        });
    }

    #[allow(dead_code)]
    pub fn draw_emblem(&self, cx: f32, cy: f32, color: Color) {
        self.gdiplus.with_graphics(self.hdc, |gp, g| {
            let rad = self.sf(5.5);
            let scx = self.sf(cx);
            let scy = self.sf(cy);
            let mut pts = [PointF { x: 0.0, y: 0.0 }; 6];
            for (i, pt) in pts.iter_mut().enumerate() {
                let a = std::f32::consts::FRAC_PI_3 * (i as f32) - std::f32::consts::FRAC_PI_6;
                pt.x = scx + rad * a.cos();
                pt.y = scy + rad * a.sin();
            }
            gp.draw_polygon_aa(g, &pts, color, self.sf(1.4));
            gp.fill_circle_aa(g, scx, scy, self.sf(1.7), color);
        });
    }

    /// Crisp anti-aliased GitHub Octocat mark inside a circular badge.
    pub fn draw_github_logo(&self, cx: f32, cy: f32, r: f32, fg: Color, bg: Color) {
        self.gdiplus.with_graphics(self.hdc, |gp, g| {
            let scx = self.sf(cx);
            let scy = self.sf(cy);
            let sr = self.sf(r);

            // Outer badge circle
            gp.fill_circle_aa(g, scx, scy, sr, fg);

            // Cat head (centered slightly above middle)
            gp.fill_circle_aa(g, scx, scy - sr * 0.08, sr * 0.44, bg);

            // Left & right cat ears
            let left_ear = [
                PointF { x: scx - sr * 0.42, y: scy - sr * 0.16 },
                PointF { x: scx - sr * 0.36, y: scy - sr * 0.62 },
                PointF { x: scx - sr * 0.08, y: scy - sr * 0.42 },
            ];
            let right_ear = [
                PointF { x: scx + sr * 0.42, y: scy - sr * 0.16 },
                PointF { x: scx + sr * 0.36, y: scy - sr * 0.62 },
                PointF { x: scx + sr * 0.08, y: scy - sr * 0.42 },
            ];
            gp.fill_polygon_aa(g, &left_ear, bg);
            gp.fill_polygon_aa(g, &right_ear, bg);

            // Lower torso reaching bottom rim
            let torso = [
                PointF { x: scx - sr * 0.24, y: scy + sr * 0.26 },
                PointF { x: scx + sr * 0.24, y: scy + sr * 0.26 },
                PointF { x: scx + sr * 0.30, y: scy + sr * 0.96 },
                PointF { x: scx - sr * 0.30, y: scy + sr * 0.96 },
            ];
            gp.fill_polygon_aa(g, &torso, bg);

            // Iconic curved left tail
            let tail = [
                PointF { x: scx - sr * 0.22, y: scy + sr * 0.64 },
                PointF { x: scx - sr * 0.56, y: scy + sr * 0.58 },
                PointF { x: scx - sr * 0.68, y: scy + sr * 0.36 },
            ];
            gp.draw_lines_aa(g, &tail, bg, (sr * 0.16).max(1.2));
        });
    }

    pub fn draw_section_heading(&mut self, x: f32, y: f32, title: &str) {
        self.draw_slash_motif(x, y + 4.0, self.pal.accent);
        self.text(
            RectF::new(x + 18.0, y, 220.0, 18.0),
            title,
            10,
            true,
            self.pal.text_primary,
            TextAlign::Left,
        );
    }

    pub fn draw_telemetry_bar(&self, r: RectF, frac: f32, start: Color, end: Color) {
        self.fill_rect(r, self.pal.bar_track);
        let c = frac.clamp(0.0, 1.0);
        if c > 0.005 {
            let fill_w = r.w * c;
            let steps = 16usize;
            let seg_w = fill_w / steps as f32;
            for i in 0..steps {
                let t = i as f32 / (steps - 1) as f32;
                let col = start.lerp(end, t);
                self.fill_rect(
                    RectF::new(r.x + seg_w * i as f32, r.y, seg_w + 0.6, r.h),
                    col,
                );
            }
        }
    }

    pub fn hovered(&self, r: RectF) -> bool {
        r.contains(self.input.mouse_x, self.input.mouse_y)
    }

    pub fn clicked(&self, r: RectF) -> bool {
        self.input.clicked && self.hovered(r)
    }

    pub fn underline_tab(&mut self, r: RectF, label: &str, selected: bool) -> bool {
        let hov = self.hovered(r);
        if selected {
            let tint = self.pal.accent.blend_over(
                self.pal.bg_panel,
                if self.pal.is_dark { 0.14 } else { 0.08 },
            );
            self.fill_rect(r, tint);
            self.fill_rect(RectF::new(r.x, r.bottom() - 2.0, r.w, 2.0), self.pal.accent);
        } else if hov {
            self.fill_rect(r, self.pal.bg_widget_hover);
        }

        let fg = if selected || hov {
            self.pal.text_primary
        } else {
            self.pal.text_secondary
        };
        self.text(r, label, 9, selected, fg, TextAlign::Center);
        self.clicked(r)
    }

    pub fn button(&mut self, r: RectF, label: &str, active: bool, accent_border: Option<Color>) -> bool {
        let hov = self.hovered(r);
        let bg = if active {
            self.pal.accent.blend_over(
                self.pal.bg_panel,
                if self.pal.is_dark { 0.16 } else { 0.08 },
            )
        } else if hov {
            self.pal.bg_widget_hover
        } else {
            self.pal.bg_widget
        };
        let border = accent_border.unwrap_or(if active {
            self.pal.accent
        } else if hov {
            self.pal.border_strong
        } else {
            self.pal.border
        });
        let fg = if active {
            self.pal.accent
        } else {
            self.pal.text_primary
        };

        self.fill_rect(r, bg);
        self.stroke_rect(r, border);
        self.text(r, label, 9, false, fg, TextAlign::Center);
        self.clicked(r)
    }

    pub fn checkbox(&mut self, r: RectF, label: &str, checked: &mut bool) -> bool {
        let hov = self.hovered(r);
        let box_r = RectF::new(r.x, r.y + (r.h - 14.0) * 0.5, 14.0, 14.0);
        let bg = if *checked {
            self.pal.accent
        } else if hov {
            self.pal.bg_widget_hover
        } else {
            self.pal.bg_widget
        };
        self.fill_rect(box_r, bg);
        self.stroke_rect(
            box_r,
            if *checked {
                self.pal.accent
            } else {
                self.pal.border_strong
            },
        );
        if *checked {
            // Crisp checkmark via GDI+
            self.gdiplus.with_graphics(self.hdc, |gp, g| {
                let pts = [
                    PointF {
                        x: self.sf(box_r.x + 3.0),
                        y: self.sf(box_r.y + 7.2),
                    },
                    PointF {
                        x: self.sf(box_r.x + 6.0),
                        y: self.sf(box_r.y + 10.2),
                    },
                    PointF {
                        x: self.sf(box_r.x + 11.2),
                        y: self.sf(box_r.y + 4.0),
                    },
                ];
                gp.draw_lines_aa(g, &pts, Color::rgb(255, 255, 255), self.sf(1.6));
            });
        }
        self.text(
            RectF::new(r.x + 20.0, r.y, (r.w - 20.0).max(10.0), r.h),
            label,
            9,
            false,
            self.pal.text_primary,
            TextAlign::Left,
        );
        if self.clicked(r) {
            *checked = !*checked;
            true
        } else {
            false
        }
    }

    pub fn slider_f64(
        &mut self,
        id: u32,
        r: RectF,
        val: &mut f64,
        min: f64,
        max: f64,
        step: f64,
    ) -> bool {
        let mut changed = false;
        if self.input.clicked && self.hovered(r) {
            self.input.active_id = Some(id);
        }
        if self.input.active_id == Some(id) && self.input.mouse_down {
            let t = ((self.input.mouse_x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
            let raw = min + t * (max - min);
            let snapped = if step > 0.0 {
                ((raw / step).round() * step).clamp(min, max)
            } else {
                raw.clamp(min, max)
            };
            if (snapped - *val).abs() > 1e-6 {
                *val = snapped;
                changed = true;
            }
        }

        let frac = ((*val - min) / (max - min).max(1e-6)).clamp(0.0, 1.0) as f32;
        let cy = r.y + r.h * 0.5;
        let track = RectF::new(r.x, cy - 1.5, r.w, 3.0);
        self.fill_rect(track, self.pal.bar_track);
        self.fill_rect(RectF::new(r.x, cy - 1.5, r.w * frac, 3.0), self.pal.accent);

        let kx = r.x + r.w * frac;
        let knob = RectF::new(kx - 5.0, cy - 6.0, 10.0, 12.0);
        self.fill_rect(knob, self.pal.bg_panel);
        self.stroke_rect(
            knob,
            if self.input.active_id == Some(id) || self.hovered(r) {
                self.pal.accent
            } else {
                self.pal.border_strong
            },
        );
        changed
    }

    pub fn stepper_u8(
        &mut self,
        r: RectF,
        val: &mut u8,
        min: u8,
        max: u8,
        step: u8,
        suffix: &str,
    ) -> bool {
        let btn_w = 22.0;
        let minus = RectF::new(r.x, r.y, btn_w, r.h);
        let plus = RectF::new(r.right() - btn_w, r.y, btn_w, r.h);
        let mid = RectF::new(r.x + btn_w, r.y, (r.w - btn_w * 2.0).max(20.0), r.h);

        let mut changed = false;
        if self.button(minus, "-", false, None) && *val > min {
            *val = val.saturating_sub(step).max(min);
            changed = true;
        }
        self.fill_rect(mid, self.pal.bg_inset);
        self.stroke_rect(mid, self.pal.border);
        self.text(
            mid,
            &format!("{}{suffix}", *val),
            9,
            false,
            self.pal.text_primary,
            TextAlign::Center,
        );
        if self.button(plus, "+", false, None) && *val < max {
            *val = val.saturating_add(step).min(max);
            changed = true;
        }
        changed
    }

    /// Circular `?` help button; queues a deferred multi-line tooltip on hover.
    pub fn help_icon(&mut self, cx: f32, cy: f32, tip: &str) {
        let r = 7.0_f32;
        let hit = RectF::new(cx - r - 2.0, cy - r - 2.0, (r + 2.0) * 2.0, (r + 2.0) * 2.0);
        let hov = self.hovered(hit);
        let ring_col = if hov {
            self.pal.accent
        } else {
            self.pal.border_strong
        };
        let fill_col = if hov {
            self.pal.accent.blend_over(
                self.pal.bg_panel,
                if self.pal.is_dark { 0.18 } else { 0.10 },
            )
        } else {
            self.pal.bg_inset
        };

        self.gdiplus.with_graphics(self.hdc, |gp, g| {
            gp.fill_circle_aa(g, self.sf(cx), self.sf(cy), self.sf(r), fill_col);
            gp.draw_circle_aa(g, self.sf(cx), self.sf(cy), self.sf(r), ring_col, self.sf(1.1));
        });
        self.text(
            RectF::new(cx - r, cy - r - 0.5, r * 2.0, r * 2.0),
            "?",
            8,
            true,
            if hov {
                self.pal.accent
            } else {
                self.pal.text_muted
            },
            TextAlign::Center,
        );
        if hov {
            self.pending_tooltip = Some((cx + 12.0, cy - 8.0, tip.to_string()));
        }
    }

    /// Renders any queued tooltip on top of the entire UI with word-wrap and clamping.
    pub fn render_pending_tooltip(&mut self) {
        let Some((anchor_x, anchor_y, text)) = self.pending_tooltip.take() else {
            return;
        };
        let max_w_dip = 290.0_f32;
        let pad_dip = 10.0_f32;
        let font = self.fonts.get(8, false);
        let wide: Vec<u16> = text.encode_utf16().collect();

        let mut calc_rc = RECT {
            left: 0,
            top: 0,
            right: self.s(max_w_dip - pad_dip * 2.0),
            bottom: 0,
        };
        unsafe {
            let old = SelectObject(self.hdc, font as *mut _);
            DrawTextW(
                self.hdc,
                wide.as_ptr(),
                wide.len() as i32,
                &mut calc_rc,
                DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT,
            );
            SelectObject(self.hdc, old);
        }

        let box_w = ((calc_rc.right - calc_rc.left) as f32 / self.scale + pad_dip * 2.0)
            .clamp(120.0, max_w_dip);
        let box_h = ((calc_rc.bottom - calc_rc.top) as f32 / self.scale + pad_dip * 2.0).max(32.0);

        let mut x = anchor_x;
        let mut y = anchor_y;
        if x + box_w + 10.0 > self.width {
            x = (anchor_x - box_w - 24.0).max(10.0);
        }
        if y + box_h + 10.0 > self.height {
            y = (self.height - box_h - 10.0).max(10.0);
        }
        let box_r = RectF::new(x, y, box_w, box_h);

        // Subtle shadow + crisp bordered card
        let shadow = RectF::new(x + 2.0, y + 2.0, box_w, box_h);
        self.fill_rect(
            shadow,
            if self.pal.is_dark {
                Color::rgb(6, 6, 8)
            } else {
                Color::rgb(205, 207, 212)
            },
        );
        self.fill_rect(box_r, self.pal.bg_panel);
        self.stroke_rect(box_r, self.pal.accent);

        let mut text_rc = self.to_rect(box_r.inset(pad_dip));
        unsafe {
            let old = SelectObject(self.hdc, font as *mut _);
            SetBkMode(self.hdc, TRANSPARENT as i32);
            SetTextColor(self.hdc, self.pal.text_primary.colorref());
            DrawTextW(
                self.hdc,
                wide.as_ptr(),
                wide.len() as i32,
                &mut text_rc,
                DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
            );
            SelectObject(self.hdc, old);
        }
    }
}
