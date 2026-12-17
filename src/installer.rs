use super::{deploy, paths, wide, Com, Result, APP};
use std::{
    cell::Cell,
    fs, io,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows::{
    core::PCWSTR,
    Win32::{Foundation::HWND as DialogOwner, System::Com::*, UI::Shell::*},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Registry::*},
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const AGREEMENT: &str = include_str!("../AGREEMENT.txt");
const WIDTH: i32 = 574;
const HEIGHT: i32 = 506;
const DIRECTORY: i32 = 101;
const BROWSE: i32 = 102;
const TERMS: i32 = 103;
const CONSENT: i32 = 104;
const ACTION: i32 = IDOK;
const CANCEL: i32 = IDCANCEL;

fn text(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn destination(input: &str, agreed: bool) -> io::Result<PathBuf> {
    if !agreed {
        return Err(io::Error::other("请先阅读并同意用户协议与免责声明。"));
    }
    let path = input.trim().trim_matches('"').replace('/', "\\");
    let b = path.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || &b[1..3] != b":\\" {
        return Err(io::Error::other(
            r"请输入本地绝对路径，例如 D:\Apps\peACEful。",
        ));
    }
    for part in path[3..].split('\\').filter(|s| !s.is_empty()) {
        let stem = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        if part.ends_with(['.', ' '])
            || part.contains(['*', '?', '"', '<', '>', '|', ':'])
            || part.chars().any(char::is_control)
            || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || matches!(
                stem.as_bytes(),
                [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9']
            )
        {
            return Err(io::Error::other(
                "路径中有无效的文件夹名称。请重新选择安装目录。",
            ));
        }
    }
    let dir = PathBuf::from(path);
    if dir.is_file()
        || dir
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
    {
        return Err(io::Error::other("请选择文件夹，不要填写可执行文件名。"));
    }
    let exe = dir.join("peACEful.exe");
    if wide(&exe).len() > 260 {
        return Err(io::Error::other("路径过长，请选择较短的安装目录。"));
    }
    Ok(exe)
}

unsafe fn browse(owner: HWND, initial: &Path) -> Result<Option<PathBuf>> {
    let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
    dialog.SetOptions(
        FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_DONTADDTORECENT,
    )?;
    dialog.SetTitle(windows::core::w!("选择 peACEful 安装目录"))?;
    dialog.SetOkButtonLabel(windows::core::w!("选择文件夹"))?;
    if let Some(folder) = initial.ancestors().find(|p| p.is_dir()) {
        let item: windows::core::Result<IShellItem> =
            SHCreateItemFromParsingName(PCWSTR(wide(folder).as_ptr()), None);
        if let Ok(item) = item {
            let _ = dialog.SetFolder(&item);
        }
    }
    if let Err(e) = dialog.Show(DialogOwner(owner)) {
        if e.code() == windows::core::HRESULT::from_win32(ERROR_CANCELLED) {
            return Ok(None);
        }
        return Err(e.into());
    }
    let raw = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
    let value = raw.to_string();
    CoTaskMemFree(Some(raw.0.cast()));
    Ok(Some(PathBuf::from(value?)))
}

#[derive(Clone, Copy, Default)]
struct Ui {
    dpi: i32,
    done: bool,
    busy: bool,
    dark: bool,
    font: HFONT,
    brush: HBRUSH,
}
thread_local! {static UI:Cell<Ui>=Cell::new(Ui::default());}
fn ui() -> Ui {
    UI.with(Cell::get)
}
fn update(f: impl FnOnce(&mut Ui)) {
    UI.with(|s| {
        let mut v = s.get();
        f(&mut v);
        s.set(v)
    })
}
fn scale(x: i32) -> i32 {
    (x * ui().dpi + 48) / 96
}
fn color(light: u32, dark: u32) -> u32 {
    (if ui().dark { dark } else { light }).swap_bytes() >> 8
}
fn fg() -> u32 {
    color(0x192521, 0xf1f5f3)
}
fn muted() -> u32 {
    color(0x52615a, 0xbac7c1)
}
fn bg() -> u32 {
    color(0xf6f8f7, 0x202422)
}
fn field() -> u32 {
    color(0xffffff, 0x2c312f)
}
fn accent() -> u32 {
    color(0x08775a, 0x6ae1b3)
}
fn border() -> u32 {
    color(0xd2dbd6, 0x49524e)
}
fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: scale(x),
        top: scale(y),
        right: scale(x + w),
        bottom: scale(y + h),
    }
}
unsafe fn fill(dc: HDC, r: RECT, c: u32) {
    let brush = CreateSolidBrush(c);
    FillRect(dc, &r, brush);
    DeleteObject(brush);
}
unsafe fn rounded(dc: HDC, r: RECT, inside: u32, edge: u32) {
    let brush = CreateSolidBrush(inside);
    let pen = CreatePen(PS_SOLID, 1, edge);
    let ob = SelectObject(dc, brush);
    let op = SelectObject(dc, pen);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, scale(13), scale(13));
    SelectObject(dc, op);
    SelectObject(dc, ob);
    DeleteObject(pen);
    DeleteObject(brush);
}
unsafe fn font(size: i32, weight: i32) -> HFONT {
    CreateFontW(
        -scale(size),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as _,
        0,
        0,
        ANTIALIASED_QUALITY as _,
        0,
        w!("Microsoft YaHei UI"),
    )
}
unsafe fn label(dc: HDC, mut r: RECT, s: &str, sz: i32, bold: bool, c: u32, align: u32) {
    let f = font(sz, if bold { 600 } else { 400 });
    let old = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, c);
    DrawTextW(
        dc,
        text(s).as_ptr(),
        -1,
        &mut r,
        DT_SINGLELINE | DT_NOPREFIX | DT_VCENTER | DT_END_ELLIPSIS | align,
    );
    SelectObject(dc, old);
    DeleteObject(f);
}
unsafe fn value(h: HWND, id: i32) -> String {
    let edit = GetDlgItem(h, id);
    let mut v = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
    let n = GetWindowTextW(edit, v.as_mut_ptr(), v.len() as i32);
    String::from_utf16_lossy(&v[..n as usize])
}
unsafe fn agreed(h: HWND) -> bool {
    SendDlgItemMessageW(h, CONSENT, BM_GETCHECK, 0, 0) == BST_CHECKED as isize
}
unsafe fn icon() -> HICON {
    #[cfg(test)]
    {
        // The test harness has no resources. Use the packaged app's actual icon.
        use windows_sys::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_LIBRARY_AS_DATAFILE};
        static MODULE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let module = *MODULE.get_or_init(|| {
            LoadLibraryExW(
                w!(r"target\package\peACEful.exe"),
                null_mut(),
                LOAD_LIBRARY_AS_DATAFILE,
            ) as usize
        });
        if module != 0 {
            let i = LoadIconW(module as HINSTANCE, 1usize as _);
            if !i.is_null() {
                return i;
            }
        }
    }
    let i = LoadIconW(GetModuleHandleW(null()), 1usize as _);
    if i.is_null() {
        LoadIconW(null_mut(), IDI_APPLICATION)
    } else {
        i
    }
}
unsafe fn paint(h: HWND, dc: HDC) {
    let done = ui().done;
    fill(dc, rect(0, 0, WIDTH, HEIGHT), bg());
    fill(dc, rect(0, 438, WIDTH, 68), color(0xedf2ef, 0x191d1b));
    fill(dc, rect(0, 438, WIDTH, 1), border());
    DrawIconEx(
        dc,
        scale(26),
        scale(23),
        icon(),
        scale(45),
        scale(45),
        0,
        null_mut(),
        DI_NORMAL,
    );
    label(
        dc,
        rect(84, 16, 320, 33),
        if done {
            "安装完成"
        } else {
            "安装 peACEful"
        },
        22,
        true,
        fg(),
        DT_LEFT,
    );
    label(
        dc,
        rect(85, 50, 425, 22),
        if done {
            "已创建桌面快捷方式。"
        } else {
            "安装程序会在桌面创建 peACEful 快捷方式。"
        },
        13,
        false,
        muted(),
        DT_LEFT,
    );
    label(
        dc,
        rect(440, 20, 106, 26),
        concat!("v", env!("CARGO_PKG_VERSION")),
        13,
        false,
        muted(),
        DT_RIGHT,
    );
    label(
        dc,
        rect(28, 91, 500, 24),
        "安装位置",
        14,
        true,
        fg(),
        DT_LEFT,
    );
    if done {
        rounded(dc, rect(28, 122, 518, 40), field(), border());
        label(
            dc,
            rect(40, 122, 493, 40),
            &value(h, DIRECTORY),
            14,
            false,
            fg(),
            DT_LEFT,
        );
        label(
            dc,
            rect(28, 192, 510, 28),
            "如何使用",
            16,
            true,
            fg(),
            DT_LEFT,
        );
        for (i, line) in [
            "双击桌面快捷方式，确认管理员权限。",
            "在任务栏的托盘区域找到绿色叶片图标。",
            "左键打开面板，右键调整轮询间隔和开机自启。",
        ]
        .iter()
        .enumerate()
        {
            let y = 236 + i as i32 * 48;
            rounded(dc, rect(29, y, 27, 27), field(), border());
            label(
                dc,
                rect(29, y, 27, 27),
                &(i + 1).to_string(),
                13,
                true,
                accent(),
                DT_CENTER,
            );
            label(dc, rect(68, y, 476, 27), line, 14, false, fg(), DT_LEFT);
        }
    } else {
        rounded(
            dc,
            rect(28, 122, 420, 36),
            field(),
            if GetFocus() == GetDlgItem(h, DIRECTORY) {
                accent()
            } else {
                border()
            },
        );
        label(
            dc,
            rect(28, 165, 520, 22),
            "可输入新目录，安装时会自动创建。",
            12,
            false,
            muted(),
            DT_LEFT,
        );
        label(
            dc,
            rect(28, 198, 514, 27),
            "用户协议与免责声明",
            14,
            true,
            fg(),
            DT_LEFT,
        );
        rounded(dc, rect(28, 232, 518, 144), field(), border());
    }
    label(
        dc,
        rect(28, 455, 280, 34),
        if done {
            "peACEful 已准备就绪"
        } else if agreed(h) {
            "已同意协议，可以安装"
        } else {
            "请先阅读并同意协议"
        },
        13,
        false,
        muted(),
        DT_LEFT,
    );
}

unsafe fn draw_button(h: HWND, item: &DRAWITEMSTRUCT) {
    let id = item.CtlID as i32;
    let primary = id == ACTION;
    let dc = item.hDC;
    let r = item.rcItem;
    let down = item.itemState & ODS_SELECTED != 0;
    let enabled = item.itemState & ODS_DISABLED == 0;
    fill(
        dc,
        r,
        if id == BROWSE {
            bg()
        } else {
            color(0xedf2ef, 0x191d1b)
        },
    );
    let (surface, ink, stroke) = if !enabled {
        (
            color(0xd9dfdc, 0x39403c),
            color(0x77817b, 0x959f99),
            border(),
        )
    } else if primary {
        (
            if down {
                color(0x05553f, 0x47c296)
            } else {
                accent()
            },
            color(0xffffff, 0x113927),
            accent(),
        )
    } else {
        (if down { bg() } else { field() }, fg(), border())
    };
    rounded(dc, r, surface, stroke);
    label(dc, r, &value(h, id), 14, primary, ink, DT_CENTER);
    if item.itemState & ODS_FOCUS != 0 {
        let mut focus = r;
        InflateRect(&mut focus, -scale(4), -scale(4));
        DrawFocusRect(dc, &focus);
    }
}

unsafe fn sync(h: HWND) {
    EnableWindow(GetDlgItem(h, ACTION), (ui().done || agreed(h)) as i32);
    InvalidateRect(h, null(), 0);
}
unsafe fn do_install(h: HWND) -> Result<()> {
    let exe = destination(&value(h, DIRECTORY), agreed(h))?;
    #[cfg(not(test))]
    let desktop = paths::folder(&windows_sys::Win32::UI::Shell::FOLDERID_Desktop)?;
    #[cfg(test)]
    let desktop = std::env::current_dir()?.join("target/安装向导验证/桌面");
    if exe.try_exists()? && fs::read(&exe)? != APP {
        let warning = format!("目标目录已有 peACEful.exe。是否替换？\n\n{}", exe.display());
        if MessageBoxW(
            h,
            text(&warning).as_ptr(),
            w!("确认更新"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        ) != IDYES
        {
            return Ok(());
        }
    }
    // Keep a previously enabled elevated task on its protected path. Never
    // point a highest-privilege task at an arbitrary user-selected directory.
    #[cfg(not(test))]
    let sync_startup = {
        let protected = paths::installed()?;
        if !exe.as_os_str().eq_ignore_ascii_case(protected.as_os_str())
            && crate::startup::enabled()
            && fs::read(&protected).ok().as_deref() != Some(APP)
        {
            let prompt=format!("已开启免 UAC 自启。是否同时更新自启使用的副本？\n\n{}\n\n选择“否”将仅安装到所选目录，保留现有自启设置。",protected.display());
            match MessageBoxW(
                h,
                text(&prompt).as_ptr(),
                w!("更新自启副本"),
                MB_YESNOCANCEL | MB_ICONQUESTION,
            ) {
                IDYES => Some(protected),
                IDNO => None,
                _ => return Ok(()),
            }
        } else {
            None
        }
    };
    deploy(&exe, &desktop)?;
    #[cfg(not(test))]
    if let Some(protected) = sync_startup {
        if let Err(e) = paths::write_exe(&protected, APP) {
            let warning =
                format!("安装已完成，但自启副本更新失败。\n{e}\n请退出旧版后重新运行安装程序。");
            MessageBoxW(
                h,
                text(&warning).as_ptr(),
                w!("peACEful 安装程序"),
                MB_ICONWARNING,
            );
        }
    }
    update(|u| u.done = true);
    for id in [BROWSE, DIRECTORY, CONSENT, TERMS] {
        ShowWindow(GetDlgItem(h, id), SW_HIDE);
    }
    SetDlgItemTextW(h, ACTION, w!("完成"));
    SetDlgItemTextW(h, CANCEL, w!("打开目录"));
    SetFocus(GetDlgItem(h, ACTION));
    sync(h);
    Ok(())
}
unsafe fn command(h: HWND, id: i32) -> Result<()> {
    match id {
        CONSENT => sync(h),
        BROWSE if !ui().done => {
            let dir = value(h, DIRECTORY);
            let start = destination(&dir, true)
                .ok()
                .and_then(|p| p.parent().map(Path::to_owned))
                .unwrap_or_default();
            if let Some(dir) = browse(h, &start)? {
                SetDlgItemTextW(h, DIRECTORY, wide(&dir).as_ptr());
            }
        }
        ACTION if ui().done => {
            DestroyWindow(h);
        }
        ACTION if agreed(h) => do_install(h)?,
        CANCEL if ui().done => {
            let exe = destination(&value(h, DIRECTORY), true)?;
            let dir = wide(exe.parent().unwrap());
            if windows_sys::Win32::UI::Shell::ShellExecuteW(
                h,
                w!("open"),
                dir.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            ) as isize
                <= 32
            {
                return Err(io::Error::last_os_error().into());
            }
        }
        CANCEL => {
            DestroyWindow(h);
        }
        _ => (),
    }
    Ok(())
}
unsafe extern "system" fn procedure(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_COMMAND => {
            let id = (wp & 0xffff) as i32;
            if id == DIRECTORY {
                InvalidateRect(h, null(), 0);
                return 0;
            }
            if wp >> 16 == BN_CLICKED as usize
                && !ui().busy
                && matches!(id, CONSENT | BROWSE | ACTION | CANCEL)
            {
                update(|u| u.busy = true);
                if let Err(e) = command(h, id) {
                    let hint = if id == ACTION {
                        "\n\n如正在更新，请先退出托盘里的旧版再重试。"
                    } else {
                        ""
                    };
                    MessageBoxW(
                        h,
                        text(&format!("{e}{hint}")).as_ptr(),
                        w!("peACEful 安装程序"),
                        MB_ICONWARNING,
                    );
                }
                update(|u| u.busy = false);
            }
            return 0;
        }
        WM_DRAWITEM if lp != 0 => {
            draw_button(h, &*(lp as *const DRAWITEMSTRUCT));
            return 1;
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            paint(h, dc);
            EndPaint(h, &ps);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let dc = wp as HDC;
            SetTextColor(dc, fg());
            if lp as HWND == GetDlgItem(h, CONSENT) {
                SetBkColor(dc, bg());
                SetDCBrushColor(dc, bg());
                return GetStockObject(DC_BRUSH) as isize;
            }
            SetBkColor(dc, field());
            return ui().brush as isize;
        }
        WM_DPICHANGED => {
            let r = &*(lp as *const RECT);
            update(|u| u.dpi = (wp & 65535) as _);
            SetWindowPos(
                h,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            layout(h);
            return 0;
        }
        WM_SETTINGCHANGE => {
            theme(h);
            return 0;
        }
        WM_DESTROY => {
            DeleteObject(ui().font);
            DeleteObject(ui().brush);
            PostQuitMessage(0);
            return 0;
        }
        _ => (),
    }
    DefWindowProcW(h, msg, wp, lp)
}
unsafe fn theme(h: HWND) {
    let mut light = 1u32;
    RegGetValueW(
        HKEY_CURRENT_USER,
        w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
        w!("AppsUseLightTheme"),
        RRF_RT_REG_DWORD,
        null_mut(),
        (&raw mut light).cast(),
        &mut 4,
    );
    let dark = (light == 0) as i32;
    DwmSetWindowAttribute(
        h,
        DWMWA_USE_IMMERSIVE_DARK_MODE as _,
        (&raw const dark).cast(),
        4,
    );
    update(|u| u.dark = dark != 0);
    let brush = CreateSolidBrush(field());
    DeleteObject(ui().brush);
    update(|u| u.brush = brush);
    for id in [DIRECTORY, TERMS, CONSENT] {
        SetWindowTheme(
            GetDlgItem(h, id),
            if dark != 0 {
                w!("DarkMode_Explorer")
            } else {
                w!("Explorer")
            },
            null(),
        );
    }
    InvalidateRect(h, null(), 0);
}

unsafe fn layout(h: HWND) {
    let old = ui().font;
    let f = font(14, 400);
    update(|u| u.font = f);
    for (id, x, y, w, hgt) in [
        (DIRECTORY, 39, 131, 398, 23),
        (BROWSE, 458, 122, 88, 36),
        (TERMS, 40, 242, 496, 124),
        (CONSENT, 29, 386, 303, 32),
        (CANCEL, 326, 454, 103, 36),
        (ACTION, 439, 454, 107, 36),
    ] {
        let c = GetDlgItem(h, id);
        SendMessageW(c, WM_SETFONT, f as _, 0);
        MoveWindow(c, scale(x), scale(y), scale(w), scale(hgt), 1);
    }
    DeleteObject(old);
    InvalidateRect(h, null(), 0);
}
unsafe fn create(default_dir: &Path) -> Result<HWND> {
    let class = w!("peACEful.Setup");
    let instance = GetModuleHandleW(null());
    let wc = WNDCLASSW {
        hInstance: instance,
        lpfnWndProc: Some(procedure),
        lpszClassName: class,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hIcon: icon(),
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
        return Err(io::Error::last_os_error().into());
    }
    UI.with(|s| {
        s.set(Ui {
            dpi: GetDpiForSystem() as _,
            ..Default::default()
        })
    });
    let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    let mut r = rect(0, 0, WIDTH, HEIGHT);
    AdjustWindowRectExForDpi(&mut r, style, 0, 0, ui().dpi as _);
    let mut area = RECT::default();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut area).cast(), 0);
    let frame_width = r.right - r.left - scale(WIDTH);
    let frame_height = r.bottom - r.top - scale(HEIGHT);
    let max_dpi = ((area.bottom - area.top - frame_height - 8) * 96 / HEIGHT)
        .min((area.right - area.left - frame_width - 8) * 96 / WIDTH);
    if max_dpi > 0 && max_dpi < ui().dpi {
        update(|u| u.dpi = max_dpi);
    }
    let width = scale(WIDTH) + frame_width;
    let height = scale(HEIGHT) + frame_height;
    let h = CreateWindowExW(
        0,
        class,
        w!("peACEful 安装程序"),
        style,
        (area.left + area.right - width) / 2,
        (area.top + area.bottom - height) / 2,
        width,
        height,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if h.is_null() {
        return Err(io::Error::last_os_error().into());
    }
    let terms = AGREEMENT.replace("\r\n", "\n").replace('\n', "\r\n");
    for (id, kind, caption, extra) in [
        (
            DIRECTORY,
            w!("EDIT"),
            wide(default_dir),
            (ES_AUTOHSCROLL | ES_MULTILINE) as u32,
        ),
        (BROWSE, w!("BUTTON"), text("浏览…"), BS_OWNERDRAW as u32),
        (
            TERMS,
            w!("EDIT"),
            text(&terms),
            (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32 | WS_VSCROLL,
        ),
        (
            CONSENT,
            w!("BUTTON"),
            text("我已阅读并同意《用户协议与免责声明》"),
            BS_AUTOCHECKBOX as u32,
        ),
        (CANCEL, w!("BUTTON"), text("取消"), BS_OWNERDRAW as u32),
        (
            ACTION,
            w!("BUTTON"),
            text("安装"),
            BS_OWNERDRAW as u32 | WS_DISABLED,
        ),
    ] {
        let child = CreateWindowExW(
            0,
            kind,
            caption.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | extra,
            0,
            0,
            1,
            1,
            h,
            id as _,
            instance,
            null(),
        );
        if child.is_null() {
            return Err(io::Error::last_os_error().into());
        }
    }
    layout(h);
    SetDlgItemTextW(h, DIRECTORY, wide(default_dir).as_ptr());
    SendDlgItemMessageW(h, DIRECTORY, EM_SETSEL, 0, 0);
    SendDlgItemMessageW(h, DIRECTORY, EM_SCROLLCARET, 0, 0);
    theme(h);
    sync(h);
    Ok(h)
}
pub fn run() -> Result<()> {
    let exe = paths::installed()?;
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _com = Com;
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let h = create(exe.parent().unwrap())?;
        ShowWindow(h, SW_SHOWNORMAL);
        SetFocus(GetDlgItem(h, DIRECTORY));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
                DestroyWindow(h);
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == VK_RETURN as usize {
                let id = GetDlgCtrlID(GetFocus());
                let target = if matches!(id, BROWSE | CANCEL) {
                    id
                } else {
                    ACTION
                };
                SendDlgItemMessageW(h, target, BM_CLICK, 0, 0);
                continue;
            }
            if IsDialogMessageW(h, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_validation() {
        let dir = r"D:\游戏 工具\peACEful";
        assert!(destination(dir, false).is_err());
        assert_eq!(
            destination(dir, true).unwrap(),
            Path::new(dir).join("peACEful.exe")
        );
        for bad in [
            "",
            r"..\test",
            r"C:\test\..\other",
            r"C:\test?.txt",
            r"C:\NUL",
            r"D:\peACEful.exe",
            r"\\server\share",
            r"C:\folder:stream",
        ] {
            assert!(destination(bad, true).is_err(), "{bad}");
        }
    }

    unsafe fn preview(h: HWND, filename: &str) {
        let (width, height) = (scale(WIDTH), scale(HEIGHT));
        let dc = CreateCompatibleDC(null_mut());
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let old = SelectObject(dc, bmp);
        paint(h, dc);
        for id in [DIRECTORY, BROWSE, TERMS, CONSENT, ACTION, CANCEL] {
            if ui().done && !matches!(id, ACTION | CANCEL) {
                continue;
            }
            let child = GetDlgItem(h, id);
            let mut r = RECT::default();
            GetWindowRect(child, &mut r);
            let mut p = POINT {
                x: r.left,
                y: r.top,
            };
            ScreenToClient(h, &mut p);
            let saved = SaveDC(dc);
            SetViewportOrgEx(dc, p.x, p.y, null_mut());
            IntersectClipRect(dc, 0, 0, r.right - r.left, r.bottom - r.top);
            SendMessageW(
                child,
                WM_PRINT,
                dc as usize,
                (PRF_CLIENT | PRF_NONCLIENT | PRF_ERASEBKGND) as _,
            );
            RestoreDC(dc, saved);
        }
        GdiFlush();
        let sz = width * height * 4;
        let mut bytes = vec![66, 77];
        for n in [
            54 + sz,
            0,
            54,
            40,
            width,
            -height,
            0x200001,
            0,
            sz,
            0,
            0,
            0,
            0,
        ] {
            bytes.extend(n.to_le_bytes())
        }
        bytes.extend(std::slice::from_raw_parts(bits.cast::<u8>(), sz as usize));
        std::fs::write(format!("target/{filename}.bmp"), bytes).unwrap();
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
    }
    #[test]
    fn consent_and_custom_folder() -> Result<()> {
        let root = std::env::current_dir()?.join("target/安装向导验证");
        let desktop = root.join("桌面");
        fs::create_dir_all(&desktop)?;
        let dir = root.join(format!(
            "自选 路径 {}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis()
        ));
        let path = dir.join("peACEful.exe");
        unsafe {
            let h = create(paths::installed()?.parent().unwrap())?;
            let action = GetDlgItem(h, ACTION);
            assert_eq!(
                PathBuf::from(value(h, DIRECTORY)),
                paths::installed()?.parent().unwrap()
            );
            preview(h, "setup-start");
            assert_eq!(IsWindowEnabled(action), 0);
            assert!(!agreed(h));
            assert!(value(h, TERMS).contains("免责"));
            SetDlgItemTextW(h, DIRECTORY, wide(&dir).as_ptr());
            assert!(do_install(h).is_err());
            assert!(!path.exists());
            SendDlgItemMessageW(h, CONSENT, BM_CLICK, 0, 0);
            assert!(agreed(h));
            preview(h, "setup-checked");
            assert_ne!(IsWindowEnabled(action), 0);
            SendDlgItemMessageW(h, CONSENT, BM_CLICK, 0, 0);
            assert!(!agreed(h));
            assert_eq!(IsWindowEnabled(action), 0);
            command(h, ACTION)?;
            assert!(!path.exists());
            SendDlgItemMessageW(h, CONSENT, BM_CLICK, 0, 0);
            command(h, ACTION)?;
            assert!(ui().done);
            preview(h, "setup-finish");
            assert_eq!(value(h, ACTION), "完成");
            assert!(fs::read(path)?.as_slice() == APP);
            assert!(desktop.join("peACEful.lnk").is_file());
            DestroyWindow(h);
        }
        Ok(())
    }
}
