#![windows_subsystem = "windows"]
#![allow(non_snake_case)]
mod panel;
mod paths;
mod process;
mod startup;
mod state;

use state::{State, INTERVALS};
use std::{
    io,
    os::windows::ffi::OsStrExt,
    process::{Child, Command},
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
    },
};

use std::sync::atomic::{AtomicU32, Ordering};
static CREATED: AtomicU32 = AtomicU32::new(0);
const TRAY: u32 = WM_APP + 1;
const OPEN: u32 = WM_APP + 2;
const READY: u32 = WM_APP + 3;
const CLEAR: u32 = WM_APP + 4;
const APPLY: u32 = WM_APP + 5;
const MENU: u32 = WM_APP + 6;
const CLASS: *const u16 = w!("peACEful.Core.v1");

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn message(hwnd: HWND, msg: &str, flags: u32) {
    MessageBoxW(hwnd, wide(msg).as_ptr(), w!("peACEful"), flags);
}
unsafe fn icon() -> HICON {
    let ico = LoadIconW(GetModuleHandleW(null()), 1usize as _);
    if ico.is_null() {
        LoadIconW(null_mut(), IDI_APPLICATION)
    } else {
        ico
    }
}
unsafe fn class(name: *const u16, proc: WNDPROC) -> io::Result<HINSTANCE> {
    let h = GetModuleHandleW(null());
    let wc = WNDCLASSW {
        lpfnWndProc: proc,
        hInstance: h,
        hIcon: icon(),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: name,
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(h)
}
unsafe fn owner(hwnd: HWND) -> u32 {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    pid
}

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    if msg != 0 && msg == CREATED.load(Ordering::Relaxed) {
        PostMessageW(hwnd, WM_TIMER, 2, 0);
        return 0;
    }
    if msg == TRAY {
        match l as u32 {
            WM_LBUTTONUP | NIN_SELECT => {
                PostMessageW(hwnd, OPEN, 0, 0);
            }
            WM_RBUTTONUP | WM_CONTEXTMENU => {
                PostMessageW(hwnd, MENU, 0, 0);
            }
            _ => (),
        }
        return 0;
    }
    if msg == WM_CLOSE {
        PostQuitMessage(0);
        return 0;
    }
    DefWindowProcW(hwnd, msg, w, l)
}

unsafe fn notify(hwnd: HWND, action: u32, state: &State) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as _,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: icon(),
        ..Default::default()
    };
    let n = (0..3).filter(|i| state.status(*i) == "已优化").count();
    let status = if state.error.is_some() {
        "检测异常"
    } else if state.prefs.auto {
        "正在监控"
    } else {
        "自动优化已暂停"
    };
    let text = format!(
        "peACEful\n{status} · 每 {} 秒\n已优化 {n}/3 · {}",
        state.prefs.interval,
        state.cpu.label()
    );
    for (dest, c) in data.szTip.iter_mut().take(127).zip(text.encode_utf16()) {
        *dest = c
    }
    Shell_NotifyIconW(action, &data) != 0
}

unsafe fn menu(hwnd: HWND, state: &State) -> i32 {
    unsafe fn item(menu: HMENU, id: usize, text: &str, on: bool) {
        AppendMenuW(
            menu,
            if on { MF_CHECKED } else { MF_STRING },
            id,
            wide(text).as_ptr(),
        );
    }
    let root = CreatePopupMenu();
    let sub = CreatePopupMenu();
    for (i, s) in INTERVALS.into_iter().enumerate() {
        item(sub, i + 10, &format!("{s} 秒"), s == state.prefs.interval)
    }
    item(root, 1, "打开面板", false);
    SetMenuDefaultItem(root, 1, 0);
    item(root, 2, "立即优化", false);
    AppendMenuW(root, MF_SEPARATOR, 0, null());
    item(root, 3, "自动优化", state.prefs.auto);
    item(root, 4, "开机自启", startup::enabled());
    AppendMenuW(root, MF_POPUP, sub as _, w!("轮询间隔"));
    AppendMenuW(root, MF_SEPARATOR, 0, null());
    item(root, 5, "关于 peACEful", false);
    item(root, 6, "退出", false);
    let mut point = POINT::default();
    GetCursorPos(&mut point);
    SetForegroundWindow(hwnd);
    let id = TrackPopupMenu(
        root,
        TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
        point.x,
        point.y,
        0,
        hwnd,
        null(),
    );
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(root);
    id
}

#[derive(Default)]
struct Viewer {
    child: Option<Child>,
    hwnd: HWND,
}
impl Viewer {
    unsafe fn valid(&self, h: HWND) -> bool {
        !h.is_null() && self.child.as_ref().is_some_and(|c| c.id() == owner(h))
    }
    unsafe fn open(&mut self, core: HWND) -> io::Result<()> {
        if let Some(child) = &mut self.child {
            if child.try_wait()?.is_none() {
                if self.valid(self.hwnd) {
                    ShowWindowAsync(self.hwnd, SW_RESTORE);
                    SetForegroundWindow(self.hwnd);
                }
                return Ok(());
            }
        }
        self.hwnd = null_mut();
        let child = Command::new(std::env::current_exe()?)
            .arg("--panel")
            .arg((core as usize).to_string())
            .spawn()?;
        AllowSetForegroundWindow(child.id());
        self.child = Some(child);
        Ok(())
    }
    unsafe fn send(&self, hwnd: HWND, state: &State) {
        if !self.valid(self.hwnd) {
            return;
        }
        let text = state.snapshot();
        let copy = COPYDATASTRUCT {
            dwData: 1,
            cbData: text.len() as _,
            lpData: text.as_ptr() as _,
        };
        SendMessageTimeoutW(
            self.hwnd,
            WM_COPYDATA,
            hwnd as _,
            (&raw const copy) as _,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            750,
            null_mut(),
        );
    }
}

unsafe fn core() -> io::Result<()> {
    let lock = CreateMutexW(null(), 0, w!("Local\\peACEful.1.Tray"));
    if lock.is_null() {
        return Err(io::Error::last_os_error());
    }
    if GetLastError() == ERROR_ALREADY_EXISTS {
        let h = FindWindowW(CLASS, null());
        if !h.is_null() {
            AllowSetForegroundWindow(owner(h));
            PostMessageW(h, OPEN, 0, 0);
        }
        CloseHandle(lock);
        return Ok(());
    }
    let instance = class(CLASS, Some(tray_proc))?;
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        CLASS,
        w!("peACEful"),
        WS_POPUP,
        0,
        0,
        0,
        0,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if h.is_null() {
        return Err(io::Error::last_os_error());
    }
    let created = RegisterWindowMessageW(w!("TaskbarCreated"));
    CREATED.store(created, Ordering::Relaxed);
    ChangeWindowMessageFilterEx(h, created, MSGFLT_ALLOW, null_mut());
    let mut state = State::new();
    let mut viewer = Viewer::default();
    if !notify(h, NIM_ADD, &state) {
        SetTimer(h, 2, 3000, None);
    }
    state.poll(false);
    notify(h, NIM_MODIFY, &state);
    SetTimer(h, 1, state.prefs.interval * 1000, None);
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        let mut refresh = true;
        match msg.message {
            WM_TIMER if msg.wParam == 1 => state.poll(false),
            WM_TIMER if msg.wParam == 2 => {
                if notify(h, NIM_ADD, &state) {
                    KillTimer(h, 2);
                } else {
                    SetTimer(h, 2, 3000, None);
                }
                continue;
            }
            READY if viewer.valid(msg.wParam as HWND) => {
                viewer.hwnd = msg.wParam as _;
                viewer.send(h, &state);
                continue;
            }
            CLEAR if viewer.valid(msg.wParam as HWND) => state.logs.clear(),
            APPLY if viewer.valid(msg.wParam as HWND) => state.poll(true),
            OPEN | MENU => {
                let id = if msg.message == OPEN {
                    1
                } else {
                    menu(h, &state)
                };
                match id {
                    1 => {
                        if let Err(e) = viewer.open(h) {
                            message(h, &format!("无法打开面板\n{e}"), MB_ICONERROR);
                        }
                    }
                    2 => state.poll(true),
                    3 => {
                        state.prefs.auto = !state.prefs.auto;
                        state.save();
                        state.log(if state.prefs.auto {
                            "已开启自动优化"
                        } else {
                            "已暂停自动优化"
                        });
                        state.poll(false);
                    }
                    4 => {
                        let enable = !startup::enabled();
                        let prompt = w!(
                            r"开机自启需要将本体复制到 Program Files\peACEful 并创建登录任务。是否继续？"
                        );
                        if enable
                            && startup::portable()
                            && MessageBoxW(
                                h,
                                prompt,
                                w!("peACEful"),
                                MB_OKCANCEL | MB_ICONINFORMATION,
                            ) != IDOK
                        {
                            continue;
                        }
                        match startup::set(enable) {
                            Ok(_) => state.log(if enable {
                                "已启用开机自启"
                            } else {
                                "已关闭开机自启"
                            }),
                            Err(e) => message(h, &format!("修改开机自启失败\n{e}"), MB_ICONERROR),
                        }
                    }
                    5 => {
                        let url = wide(env!("CARGO_PKG_REPOSITORY"));
                        let mut request = SHELLEXECUTEINFOW {
                            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                            hwnd: h,
                            fMask: SEE_MASK_FLAG_NO_UI,
                            lpVerb: w!("open"),
                            lpFile: url.as_ptr(),
                            nShow: SW_SHOWNORMAL,
                            ..Default::default()
                        };
                        if ShellExecuteExW(&mut request) == 0 {
                            state.log(format!(
                                "无法打开 GitHub 项目页  {}",
                                io::Error::last_os_error()
                            ));
                        }
                    }
                    6 => break,
                    10..=15 => {
                        state.prefs.interval = INTERVALS[id as usize - 10];
                        state.save();
                        SetTimer(h, 1, state.prefs.interval * 1000, None);
                        state.log(format!("轮询间隔已设为 {} 秒", state.prefs.interval));
                    }
                    _ => continue,
                }
            }
            _ => {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                refresh = false
            }
        }
        if refresh {
            notify(h, NIM_MODIFY, &state);
            viewer.send(h, &state)
        }
    }
    if viewer.valid(viewer.hwnd) {
        PostMessageW(viewer.hwnd, WM_CLOSE, 0, 0);
    }
    notify(h, NIM_DELETE, &state);
    DestroyWindow(h);
    CloseHandle(lock);
    Ok(())
}

unsafe fn start() -> io::Result<()> {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if IsUserAnAdmin() == 0 {
        let file: Vec<_> = std::env::current_exe()?
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        let r = ShellExecuteW(
            null_mut(),
            w!("runas"),
            file.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
        if r as isize <= 32 && GetLastError() != ERROR_CANCELLED {
            return Err(io::Error::last_os_error());
        }
        return Ok(());
    }
    if std::env::args_os().nth(1).as_deref() == Some("--panel".as_ref()) {
        let parent = std::env::args_os()
            .nth(2)
            .and_then(|s| s.to_string_lossy().parse::<usize>().ok())
            .unwrap_or(0) as HWND;
        if parent.is_null() || parent != FindWindowW(CLASS, null()) {
            return Ok(());
        }
        return panel::run(parent);
    }
    core()
}
fn main() {
    unsafe {
        if let Err(e) = start() {
            message(null_mut(), &format!("启动失败\n{e}"), MB_ICONERROR)
        }
    }
}

#[cfg(test)]
mod integration {
    use super::*;
    use windows_sys::Win32::System::ProcessStatus::*;
    unsafe fn memory(stage: &str) {
        let mut info = PROCESS_MEMORY_COUNTERS_EX2::default();
        info.cb = size_of_val(&info) as u32;
        assert_ne!(
            K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut info).cast(), info.cb),
            0
        );
        println!(
            "{stage}: private WS={} KiB, committed={} KiB, total WS={} KiB",
            info.PrivateWorkingSetSize / 1024,
            info.PrivateUsage / 1024,
            info.WorkingSetSize / 1024
        );
    }
    #[test]
    #[ignore = "interactive Windows session, isolated temporary tray icon"]
    fn tray_roundtrip() {
        unsafe {
            let name = w!("peACEful.IntegrationTest");
            let instance = class(name, Some(tray_proc)).unwrap();
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                name,
                w!("peACEful test"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!h.is_null());
            let state = State::new();
            let _ = process::scan().unwrap();
            let added = notify(h, NIM_ADD, &state);
            let changed = notify(h, NIM_MODIFY, &state);
            memory("tray");
            let removed = notify(h, NIM_DELETE, &state);
            println!("tray add={added}, modify={changed}, remove={removed}");
            DestroyWindow(h);
            assert!(added && changed && removed);
            let _ = startup::enabled();
            memory("after menu COM query");
        }
    }
}
