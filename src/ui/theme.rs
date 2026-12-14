use windows_sys::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD,
};

use crate::config::ThemeMode;
use crate::hardware::resources::to_wide_null;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
    }

    pub const fn argb(self) -> u32 {
        ((self.a as u32) << 24)
            | ((self.r as u32) << 16)
            | ((self.g as u32) << 8)
            | (self.b as u32)
    }

    pub fn blend_over(self, bg: Color, alpha: f32) -> Color {
        let a = alpha.clamp(0.0, 1.0);
        let inv = 1.0 - a;
        Color::rgb(
            (self.r as f32 * a + bg.r as f32 * inv).round() as u8,
            (self.g as f32 * a + bg.g as f32 * inv).round() as u8,
            (self.b as f32 * a + bg.b as f32 * inv).round() as u8,
        )
    }

    pub fn lerp(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        Color::rgb(
            (self.r as f32 + (other.r as f32 - self.r as f32) * t).round() as u8,
            (self.g as f32 + (other.g as f32 - self.g as f32) * t).round() as u8,
            (self.b as f32 + (other.b as f32 - self.b as f32) * t).round() as u8,
        )
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub bg_titlebar: Color,
    pub bg_canvas: Color,
    pub bg_panel: Color,
    pub bg_inset: Color,
    pub bg_widget: Color,
    pub bg_widget_hover: Color,
    pub border: Color,
    pub border_strong: Color,
    pub grid_major: Color,
    pub grid_minor: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_secondary: Color,
    pub cpu_color: Color,
    pub gpu_color: Color,
    pub bar_track: Color,
    pub ok: Color,
    pub warn: Color,
    pub crit: Color,
}

impl Palette {
    /// Armoury Crate Light theme
    pub const LIGHT: Self = Self {
        is_dark: false,
        bg_titlebar: Color::rgb(232, 232, 232),
        bg_canvas: Color::rgb(245, 245, 245),
        bg_panel: Color::rgb(255, 255, 255),
        bg_inset: Color::rgb(249, 249, 250),
        bg_widget: Color::rgb(240, 240, 242),
        bg_widget_hover: Color::rgb(230, 231, 235),
        border: Color::rgb(224, 225, 228),
        border_strong: Color::rgb(196, 198, 204),
        grid_major: Color::rgb(220, 222, 226),
        grid_minor: Color::rgb(238, 239, 242),
        text_primary: Color::rgb(24, 24, 26),
        text_secondary: Color::rgb(96, 98, 106),
        text_muted: Color::rgb(142, 145, 154),
        accent: Color::rgb(208, 0, 60),
        accent_secondary: Color::rgb(45, 91, 227),
        cpu_color: Color::rgb(45, 91, 227),
        gpu_color: Color::rgb(208, 0, 60),
        bar_track: Color::rgb(224, 225, 228),
        ok: Color::rgb(22, 163, 74),
        warn: Color::rgb(217, 119, 6),
        crit: Color::rgb(220, 38, 38),
    };

    /// Armoury Crate TUF Gaming Dark theme
    pub const DARK: Self = Self {
        is_dark: true,
        bg_titlebar: Color::rgb(24, 24, 24),
        bg_canvas: Color::rgb(16, 16, 16),
        bg_panel: Color::rgb(24, 24, 26),
        bg_inset: Color::rgb(15, 15, 17),
        bg_widget: Color::rgb(34, 34, 37),
        bg_widget_hover: Color::rgb(46, 46, 51),
        border: Color::rgb(42, 42, 46),
        border_strong: Color::rgb(66, 66, 72),
        grid_major: Color::rgb(44, 46, 52),
        grid_minor: Color::rgb(28, 30, 34),
        text_primary: Color::rgb(236, 236, 238),
        text_secondary: Color::rgb(154, 156, 162),
        text_muted: Color::rgb(104, 106, 112),
        accent: Color::rgb(229, 142, 26),
        accent_secondary: Color::rgb(56, 189, 248),
        cpu_color: Color::rgb(229, 142, 26),
        gpu_color: Color::rgb(56, 189, 248),
        bar_track: Color::rgb(42, 42, 46),
        ok: Color::rgb(34, 197, 94),
        warn: Color::rgb(229, 142, 26),
        crit: Color::rgb(239, 68, 68),
    };

    pub fn resolve(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::LIGHT,
            ThemeMode::Dark => Self::DARK,
            ThemeMode::System => {
                if detect_windows_light_theme() {
                    Self::LIGHT
                } else {
                    Self::DARK
                }
            }
        }
    }

    pub fn temp_color(&self, temp: Option<u8>) -> Color {
        match temp {
            Some(t) if t >= 88 => self.crit,
            Some(t) if t >= 76 => self.warn,
            Some(_) => self.text_primary,
            None => self.text_muted,
        }
    }
}

pub fn detect_windows_light_theme() -> bool {
    let subkey = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value = to_wide_null("AppsUseLightTheme");
    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut data as *mut u32 as *mut _,
            &mut size,
        )
    };
    if status == 0 {
        data != 0
    } else {
        false
    }
}
