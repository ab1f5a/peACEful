use super::*;
use std::cell::RefCell;
use windows_sys::Win32::{
    Graphics::{Dwm::*, Gdi::*},
    UI::{
        Controls::{MARGINS, WM_MOUSELEAVE},
        Input::KeyboardAndMouse::*,
    },
};

const W: i32 = 560;
const H: i32 = 540;
const ROWS: usize = 5;
#[derive(Default)]
struct Panel {
    parent: HWND,
    lines: Vec<String>,
    scroll: usize,
    dark: bool,
    glass: bool,
    hover: u8,
}
thread_local! {static UI:RefCell<Panel>=RefCell::new(Panel::default())}
const SETTINGS: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

unsafe fn theme(h: HWND) {
    let dark = state::dword(SETTINGS, "AppsUseLightTheme") == Some(0);
    let transparent = state::dword(SETTINGS, "EnableTransparency") != Some(0);
    let attr = |k: i32, v: i32| DwmSetWindowAttribute(h, k as u32, (&raw const v).cast(), 4) >= 0;
    attr(DWMWA_USE_IMMERSIVE_DARK_MODE, dark as _);
    let glass = attr(
        DWMWA_SYSTEMBACKDROP_TYPE,
        if transparent {
            DWMSBT_MAINWINDOW
        } else {
            DWMSBT_NONE
        },
    ) && transparent;
    let margins = MARGINS {
        cxLeftWidth: if glass { -1 } else { 0 },
        ..Default::default()
    };
    let glass = DwmExtendFrameIntoClientArea(h, &margins) >= 0 && glass;
    UI.with_borrow_mut(|p| {
        p.dark = dark;
        p.glass = glass;
    });
    InvalidateRect(h, null(), 0);
}

struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
fn rgb(c: u32) -> u32 {
    c.swap_bytes() >> 8
}
impl Canvas {
    unsafe fn new(dc: HDC, width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 || width > 8192 || height > 8192 {
            return None;
        }
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        let mut data = null_mut();
        let bitmap = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut data, null_mut(), 0);
        if bitmap.is_null() {
            return None;
        }
        let mem = CreateCompatibleDC(dc);
        if mem.is_null() {
            DeleteObject(bitmap);
            return None;
        }
        let old = SelectObject(mem, bitmap);
        SetBkMode(mem, TRANSPARENT as i32);
        Some(Self {
            dc: mem,
            bitmap,
            old,
            bits: data.cast(),
            width,
            height,
        })
    }
    fn x(&self, x: i32) -> i32 {
        (x * self.width + W / 2) / W
    }
    fn y(&self, y: i32) -> i32 {
        (y * self.height + H / 2) / H
    }
    unsafe fn rect(&self, x: i32, y: i32, w: i32, h: i32, r: i32, color: u32) {
        let brush = CreateSolidBrush(rgb(color));
        let old = SelectObject(self.dc, brush);
        let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
        RoundRect(
            self.dc,
            self.x(x),
            self.y(y),
            self.x(x + w) + 1,
            self.y(y + h) + 1,
            self.x(r * 2),
            self.y(r * 2),
        );
        SelectObject(self.dc, pen);
        SelectObject(self.dc, old);
        DeleteObject(brush);
    }
    unsafe fn label(
        &self,
        text: &str,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        sz: i32,
        bold: bool,
        color: u32,
        align: u32,
    ) {
        let face = if text.is_ascii() {
            w!("Segoe UI Variable Text")
        } else {
            w!("Microsoft YaHei UI")
        };
        let font = CreateFontW(
            -self.y(sz),
            0,
            0,
            0,
            if bold { 600 } else { 400 },
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            0,
            0,
            ANTIALIASED_QUALITY as _,
            0,
            face,
        );
        let old = SelectObject(self.dc, font);
        SetTextColor(self.dc, rgb(color));
        let mut r = RECT {
            left: self.x(x),
            top: self.y(y),
            right: self.x(x + width),
            bottom: self.y(y + height),
        };
        DrawTextW(
            self.dc,
            wide(text).as_ptr(),
            -1,
            &mut r,
            align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(self.dc, old);
        DeleteObject(font);
    }
    unsafe fn draw(&self, p: &Panel) {
        let pick = |light, night| if p.dark { night } else { light };
        let bg = pick(0xf2f6f4, 0x1d2120);
        let fg = pick(0x172520, 0xf4f7f6);
        let sub = pick(0x54635e, 0xb4c2bd);
        let card = pick(0xffffff, 0x303532);
        let line = pick(0xdfe6e2, 0x424946);
        let green = pick(0x087459, 0x60dfb0);
        let tint = pick(0xdbf5e9, 0x194a3a);
        let button = if p.hover == 1 {
            pick(0x0c8364, 0x70edbf)
        } else {
            green
        };
        let value = |i: usize| p.lines.get(i).map(String::as_str).unwrap_or("—");
        let label =
            |s: &str, x, y, w, h, sz, bold, c| self.label(s, x, y, w, h, sz, bold, c, DT_LEFT);
        let box_at = |x, y, w, h| {
            self.rect(x, y, w, h, 10, line);
            self.rect(x + 1, y + 1, w - 2, h - 2, 9, card)
        };
        self.rect(-1, -1, W + 2, H + 2, 0, bg);
        let status = if value(4) == "正在监控" {
            green
        } else {
            pick(0xa35a08, 0xfbc373)
        };
        self.rect(23, 24, 9, 9, 5, status);
        label(value(4), 41, 12, 178, 32, 16, true, fg);
        self.label(
            &format!("目标 {}    ·    每 {}检查", value(2), value(3)),
            195,
            12,
            343,
            32,
            13,
            false,
            sub,
            DT_RIGHT,
        );
        for (i, x, title) in [(0, 22, "ACE 已运行"), (1, 286, "累计优化")] {
            box_at(x, 55, 252, 89);
            label(title, x + 17, 65, 174, 23, 13, false, sub);
            label(
                value(i),
                x + 16,
                86,
                180,
                45,
                33,
                true,
                if i == 1 { green } else { fg },
            );
            self.label("次", x + 196, 95, 37, 30, 13, false, sub, DT_RIGHT);
        }
        label("进程状态", 23, 153, 170, 30, 15, true, fg);
        self.label(
            "效能模式   ·   最低优先级",
            215,
            153,
            322,
            30,
            12,
            false,
            sub,
            DT_RIGHT,
        );
        box_at(22, 188, 516, 114);
        for (i, name) in process::NAMES.iter().enumerate() {
            let y = 188 + i as i32 * 38;
            if i > 0 {
                self.rect(38, y, 484, 1, 0, line)
            }
            let s = value(i + 5);
            let c = match s {
                "已优化" => green,
                "失败" => pick(0xb42727, 0xff9393),
                "部分成功" => pick(0x9b5900, 0xffc469),
                _ => sub,
            };
            self.rect(41, y + 16, 7, 7, 4, c);
            label(name, 60, y, 235, 38, 15, false, fg);
            if s == "已优化" {
                self.label(
                    &format!("最低 · {}", value(2)),
                    222,
                    y,
                    190,
                    38,
                    13,
                    false,
                    sub,
                    DT_RIGHT,
                )
            }
            self.label(s, 424, y, 94, 38, 13, false, c, DT_RIGHT);
        }
        label("运行日志", 23, 312, 130, 31, 15, true, fg);
        let n = p.lines.len().saturating_sub(8);
        if n > ROWS {
            label(
                &format!("{}–{} / {n}", p.scroll + 1, p.scroll + ROWS),
                102,
                312,
                146,
                31,
                12,
                false,
                sub,
            )
        }
        if p.hover == 2 {
            self.rect(460, 313, 78, 29, 5, tint)
        }
        self.label("清空日志", 460, 312, 78, 31, 13, false, green, DT_CENTER);
        box_at(22, 349, 516, 134);
        if n == 0 {
            self.label("暂无日志", 22, 349, 516, 134, 14, false, sub, DT_CENTER)
        }
        for (row, s) in p.lines.iter().skip(8 + p.scroll).take(ROWS).enumerate() {
            let y = 356 + row as i32 * 24;
            let (time, entry) = s.split_once("  ").unwrap_or(("", s.as_str()));
            label(time, 38, y, 68, 24, 13, false, sub);
            label(
                entry,
                108,
                y,
                410,
                24,
                13,
                false,
                if entry.contains("失败") || entry.contains("部分成功") {
                    pick(0x995300, 0xffc469)
                } else {
                    fg
                },
            );
        }
        if n > ROWS {
            let length = (118 * ROWS / n).max(14);
            let off = (118 - length) * p.scroll / (n - ROWS);
            self.rect(529, 357 + off as i32, 3, length as i32, 2, sub);
        }
        label(
            concat!("peACEful   ", env!("CARGO_PKG_VERSION")),
            23,
            492,
            180,
            36,
            13,
            false,
            sub,
        );
        self.rect(426, 494, 112, 33, 6, button);
        self.label(
            "立即优化",
            426,
            494,
            112,
            33,
            14,
            true,
            pick(0xffffff, 0x0a3227),
            DT_CENTER,
        );
        // A top-down BGRA surface preserves DWM backdrop alpha through GDI painting.
        GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize);
        for pixel in pixels {
            let c = *pixel & 0xffffff;
            *pixel = if p.glass && c == bg {
                0
            } else if p.glass && c == card {
                let a = if p.dark { 218 } else { 210 };
                (a << 24)
                    | (((c & 0xff00ff) * a / 256) & 0xff00ff)
                    | (((c & 0xff00) * a / 256) & 0xff00)
            } else {
                c | 0xff000000
            }
        }
    }
}

unsafe fn hit(h: HWND, l: isize) -> u8 {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let x = l as i16 as i32 * W / r.right.max(1);
    let y = (l >> 16) as i16 as i32 * H / r.bottom.max(1);
    match (x, y) {
        (426..=538, 494..=527) => 1,
        (460..=538, 312..=343) => 2,
        _ => 0,
    }
}
unsafe fn scroll(h: HWND, delta: isize) {
    UI.with_borrow_mut(|p| {
        p.scroll = p
            .scroll
            .saturating_add_signed(delta)
            .min(p.lines.len().saturating_sub(8 + ROWS))
    });
    InvalidateRect(h, null(), 0);
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_COPYDATA if w != 0 && w == UI.with_borrow(|p| p.parent as usize) && l != 0 => {
            let data = &*(l as *const COPYDATASTRUCT);
            if data.dwData == 1 && !data.lpData.is_null() && data.cbData < 256 * 1024 {
                let bytes =
                    std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize);
                if let Ok(s) = std::str::from_utf8(bytes) {
                    UI.with_borrow_mut(|p| {
                        p.lines = s.lines().map(str::to_owned).collect();
                        p.scroll = p.scroll.min(p.lines.len().saturating_sub(8 + ROWS))
                    });
                    InvalidateRect(h, null(), 0);
                    return 1;
                }
            }
            return 0;
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            if let Some(canvas) = Canvas::new(dc, r.right, r.bottom) {
                UI.with_borrow(|p| canvas.draw(p));
                BitBlt(dc, 0, 0, r.right, r.bottom, canvas.dc, 0, 0, SRCCOPY);
            }
            EndPaint(h, &ps);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_SETTINGCHANGE | WM_THEMECHANGED => {
            theme(h);
            return 0;
        }
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            SetWindowPos(
                h,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            return 0;
        }
        WM_MOUSEWHEEL => {
            scroll(h, -((w >> 16) as i16).signum() as isize * 2);
            return 0;
        }
        WM_MOUSEMOVE | WM_MOUSELEAVE => {
            let hover = if msg == WM_MOUSELEAVE { 0 } else { hit(h, l) };
            if hover != 0 {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            }
            if UI.with_borrow_mut(|p| std::mem::replace(&mut p.hover, hover)) != hover {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    ..Default::default()
                };
                TrackMouseEvent(&mut t);
                InvalidateRect(h, null(), 0);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            let button = hit(h, l);
            if button != 0 {
                let parent = UI.with_borrow(|p| p.parent);
                scroll(h, -200);
                PostMessageW(parent, if button == 1 { APPLY } else { CLEAR }, h as _, 0);
            }
            return 0;
        }
        WM_KEYDOWN => {
            match w as u16 {
                VK_ESCAPE => {
                    DestroyWindow(h);
                }
                VK_DOWN => scroll(h, 1),
                VK_UP => scroll(h, -1),
                VK_NEXT => scroll(h, 5),
                VK_PRIOR => scroll(h, -5),
                VK_HOME => scroll(h, -200),
                VK_END => scroll(h, 200),
                VK_RETURN => {
                    PostMessageW(UI.with_borrow(|p| p.parent), APPLY, h as _, 0);
                }
                _ => (),
            }
            return 0;
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        _ => (),
    }
    DefWindowProcW(h, msg, w, l)
}
pub unsafe fn run(parent: HWND) -> io::Result<()> {
    UI.with_borrow_mut(|p| p.parent = parent);
    let name = w!("peACEful.Panel.v1");
    let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let instance = class(name, Some(proc))?;
    let mut work = RECT::default();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0);
    let dpi = GetDpiForSystem();
    let mut r = RECT {
        right: W * dpi as i32 / 96,
        bottom: H * dpi as i32 / 96,
        ..Default::default()
    };
    AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi);
    let height = (r.bottom - r.top).min(work.bottom - work.top);
    let width = (r.right - r.left).min(work.right - work.left);
    let h = CreateWindowExW(
        0,
        name,
        w!("peACEful"),
        style,
        (work.left + work.right - width) / 2,
        (work.top + work.bottom - height) / 2,
        width,
        height,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if h.is_null() {
        return Err(io::Error::last_os_error());
    }
    theme(h);
    PostMessageW(parent, READY, h as _, 0);
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    Ok(())
}

#[test]
fn verify_panels() {
    unsafe {
        let mut p = Panel {
            lines: vec![
                "12",
                "36",
                "CPU31",
                "30 秒",
                "正在监控",
                "已优化",
                "已优化",
                "未运行",
                "20:31:06  SGuard64.exe  已优化  最低 · CPU31 · 效能模式写入错误 1",
                "20:31:06  ACE-Tray.exe  已优化  效能模式 · 最低优先级 · CPU31",
                "20:31:06  检测到 ACE 启动",
                "20:30:36  轮询间隔已设为 30 秒",
                "20:30:01  监控已启动  ·  CPU31  ·  每 30 秒检查",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            ..Default::default()
        };
        for dark in [false, true] {
            p.dark = dark;
            let canvas = Canvas::new(null_mut(), W, H).unwrap();
            canvas.draw(&p);
            let buffer = std::slice::from_raw_parts(canvas.bits.cast::<u8>(), (W * H * 4) as usize);
            assert!(buffer.chunks_exact(4).all(|p| p[3] == 255));
            let mut out = vec![66, 77];
            for n in [
                54 + W * H * 4,
                0,
                54,
                40,
                W,
                -H,
                0x200001,
                0,
                W * H * 4,
                0,
                0,
                0,
                0,
            ] {
                out.extend(n.to_le_bytes())
            }
            out.extend(buffer);
            std::fs::write(format!("target/panel-{dark}.bmp"), out).unwrap();
        }
    }
}
