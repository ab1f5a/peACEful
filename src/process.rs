use std::{io, mem::size_of, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Security::*,
    System::{Diagnostics::ToolHelp::*, SystemInformation::*, Threading::*},
};

pub const NAMES: [&str; 3] = ["ACE-Tray.exe", "SGuard64.exe", "SGuardSvc64.exe"];

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

// Administrative service processes often have a different access descriptor.
// Only retry after validating the name on a live query handle. Never request
// VM access, process control, or a change to the target's security descriptor.
unsafe fn open_for_scheduling(pid: u32) -> io::Result<Handle> {
    let mut token = null_mut();
    check(OpenProcessToken(
        GetCurrentProcess(),
        TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES,
        &mut token,
    ))?;
    let token = Handle(token);
    let mut request = TOKEN_PRIVILEGES::default();
    request.PrivilegeCount = 1;
    request.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
    check(LookupPrivilegeValueW(
        std::ptr::null(),
        SE_DEBUG_NAME,
        &mut request.Privileges[0].Luid,
    ))?;
    let mut old = TOKEN_PRIVILEGES::default();
    let mut len = 0;
    check(AdjustTokenPrivileges(
        token.0,
        0,
        &request,
        size_of_val(&old) as u32,
        &mut old,
        &mut len,
    ))?;
    if GetLastError() == ERROR_NOT_ALL_ASSIGNED {
        return Err(io::Error::from_raw_os_error(5));
    }
    let h = OpenProcess(
        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION,
        0,
        pid,
    );
    let err = io::Error::last_os_error();
    if old.PrivilegeCount != 0
        && AdjustTokenPrivileges(token.0, 0, &old, 0, null_mut(), null_mut()) == 0
    {
        // Never continue the tray loop with an unexpected token state.
        std::process::exit(1);
    }
    if h.is_null() {
        Err(err)
    } else {
        Ok(Handle(h))
    }
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn match_name(name: &[u16]) -> Option<usize> {
    NAMES.iter().position(|s| {
        s.len() == name.len()
            && name
                .iter()
                .zip(s.bytes())
                .all(|(&x, y)| x < 128 && (x as u8).eq_ignore_ascii_case(&y))
    })
}
pub fn scan() -> io::Result<Vec<(usize, u32)>> {
    unsafe {
        let snap = Handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0));
        if snap.0 == INVALID_HANDLE_VALUE {
            let err = io::Error::last_os_error();
            std::mem::forget(snap);
            return Err(err);
        }
        let mut p = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as _,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap.0, &mut p);
        let mut ids = Vec::new();
        while ok != 0 {
            let n = p
                .szExeFile
                .iter()
                .position(|&x| x == 0)
                .unwrap_or(p.szExeFile.len());
            if let Some(i) = match_name(&p.szExeFile[..n]) {
                ids.push((i, p.th32ProcessID))
            }
            ok = Process32NextW(snap.0, &mut p);
        }
        if GetLastError() != ERROR_NO_MORE_FILES {
            return Err(io::Error::last_os_error());
        }
        ids.sort_unstable();
        Ok(ids)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Cpu {
    Mask(usize),
    Set(u32, u32),
    Unknown,
}
impl Cpu {
    pub fn label(self) -> String {
        match self {
            Self::Mask(m) => format!("CPU{}", m.trailing_zeros()),
            Self::Set(_, n) => format!("CPU{n} · 软相关性"),
            Self::Unknown => "CPU 未知".into(),
        }
    }
    pub fn detect() -> Self {
        unsafe {
            if GetActiveProcessorGroupCount() == 1 {
                let (mut current, mut available) = (0, 0);
                if GetProcessAffinityMask(GetCurrentProcess(), &mut current, &mut available) != 0
                    && available != 0
                {
                    return Self::Mask(1usize << available.ilog2());
                }
            } else {
                // CPU set IDs are opaque and may not equal processor indices.
                let mut bytes = 0;
                GetSystemCpuSetInformation(null_mut(), 0, &mut bytes, null_mut(), 0);
                if bytes == 0 {
                    return Self::Unknown;
                }
                let mut buf = vec![0u64; (bytes as usize).div_ceil(8)];
                if GetSystemCpuSetInformation(
                    buf.as_mut_ptr().cast(),
                    bytes,
                    &mut bytes,
                    null_mut(),
                    0,
                ) != 0
                {
                    let mut offset = 0usize;
                    let mut entries = Vec::new();
                    while offset + size_of::<SYSTEM_CPU_SET_INFORMATION>() <= bytes as usize {
                        let item = buf
                            .as_ptr()
                            .cast::<u8>()
                            .add(offset)
                            .cast::<SYSTEM_CPU_SET_INFORMATION>()
                            .read_unaligned();
                        if item.Size < 8 {
                            break;
                        }
                        if item.Type == CpuSetInformation {
                            let set = item.Anonymous.CpuSet;
                            entries.push((set.Group, set.LogicalProcessorIndex, set.Id));
                        }
                        offset += item.Size as usize;
                    }
                    if let Some(&(_, _, id)) = entries.iter().max() {
                        return Self::Set(id, entries.len() as u32 - 1);
                    }
                }
            }
            Self::Unknown
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub index: usize,
    pub pid: u32,
    pub start: u64,
    pub state: &'static str,
    pub detail: String,
    pub changed: bool,
}

fn brief(e: io::Error) -> String {
    match e.raw_os_error() {
        Some(5) => "拒绝访问 (5)".into(),
        Some(code) => format!("错误 {code}"),
        None => e.to_string(),
    }
}
pub fn inspect(index: usize, pid: u32, cpu: Cpu, apply: bool) -> Event {
    let mut event = Event {
        index,
        pid,
        start: 0,
        state: "失败",
        detail: String::new(),
        changed: false,
    };
    if let Err(err) = inspect_inner(&mut event, cpu, apply) {
        event.detail = brief(err)
    }
    event
}
fn inspect_inner(e: &mut Event, cpu: Cpu, apply: bool) -> io::Result<()> {
    unsafe {
        let access = PROCESS_QUERY_LIMITED_INFORMATION;
        let mut h = OpenProcess(
            access | if apply { PROCESS_SET_INFORMATION } else { 0 },
            0,
            e.pid,
        );
        let mut denied = None;
        if h.is_null() && apply {
            denied = Some(io::Error::last_os_error());
            h = OpenProcess(access, 0, e.pid);
        }
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        let _handle = Handle(h);
        // Recheck image name on the opened handle to avoid PID reuse between snapshot and write.
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        check(QueryFullProcessImageNameW(
            h,
            0,
            path.as_mut_ptr(),
            &mut len,
        ))?;
        let image = String::from_utf16_lossy(&path[..len as usize]);
        if !Path::new(&image)
            .file_name()
            .unwrap_or_default()
            .eq_ignore_ascii_case(NAMES[e.index])
        {
            return Err(io::Error::other("进程已更换"));
        }
        let mut time = [FILETIME::default(); 4];
        check(GetProcessTimes(
            h,
            &mut time[0],
            &mut time[1],
            &mut time[2],
            &mut time[3],
        ))?;
        e.start = (time[0].dwHighDateTime as u64) << 32 | time[0].dwLowDateTime as u64;
        if !apply {
            e.state = "已检测";
            return Ok(());
        }
        let retry;
        if let Some(err) = denied {
            if err.raw_os_error() != Some(5) {
                return Err(err);
            }
            retry = open_for_scheduling(e.pid)?;
            h = retry.0;
        }
        let (changed, failures) = configure(h, cpu);
        e.changed = changed;
        (e.state, e.detail) = summarize(cpu, &failures);
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Setting {
    Priority,
    Efficiency,
    Affinity,
}

fn summarize(cpu: Cpu, failures: &[(Setting, String)]) -> (&'static str, String) {
    match failures {
        [] => ("已优化", format!("效能模式 · 最低优先级 · {}", cpu.label())),
        [(Setting::Efficiency, warning)] => {
            ("已优化", format!("最低 · {} · {warning}", cpu.label()))
        }
        _ => (
            if failures.len() == 3 {
                "失败"
            } else {
                "部分成功"
            },
            failures
                .iter()
                .map(|(_, msg)| msg.as_str())
                .collect::<Vec<_>>()
                .join("，"),
        ),
    }
}

unsafe fn configure(h: HANDLE, cpu: Cpu) -> (bool, Vec<(Setting, String)>) {
    let mut changed = false;
    let mut errors = vec![];
    let mut ensure = |setting: Setting,
                      name: &str,
                      get: &dyn Fn() -> io::Result<bool>,
                      set: &dyn Fn() -> io::Result<()>| {
        let result = (|| {
            match get() {
                Ok(true) => return Ok(()),
                Ok(false) => (),
                // Some Windows builds support setting EcoQoS before supporting its query.
                Err(e)
                    if setting == Setting::Efficiency
                        && matches!(e.raw_os_error(), Some(1 | 87 | 50)) =>
                {
                    ()
                }
                Err(e) => return Err(io::Error::other(format!("读取{}", brief(e)))),
            }
            set().map_err(|e| io::Error::other(format!("写入{}", brief(e))))?;
            if get().map_err(|e| io::Error::other(format!("回读{}", brief(e))))? {
                changed = true;
                Ok(())
            } else {
                Err(io::Error::other("回读未生效"))
            }
        })();
        if let Err(e) = result {
            errors.push((setting, format!("{name}{}", brief(e))))
        }
    };
    ensure(
        Setting::Priority,
        "优先级",
        &|| {
            let p = GetPriorityClass(h);
            check((p != 0) as i32)?;
            Ok(p == IDLE_PRIORITY_CLASS)
        },
        &|| check(SetPriorityClass(h, IDLE_PRIORITY_CLASS)),
    );
    let flag = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;
    let read = || {
        let mut cfg = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ..Default::default()
        };
        check(GetProcessInformation(
            h,
            ProcessPowerThrottling,
            (&raw mut cfg).cast(),
            size_of_val(&cfg) as u32,
        ))?;
        Ok::<_, io::Error>(cfg)
    };
    ensure(
        Setting::Efficiency,
        "效能模式",
        &|| {
            let cfg = read()?;
            Ok(cfg.ControlMask & cfg.StateMask & flag != 0)
        },
        &|| {
            let mut cfg = read().unwrap_or(PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ..Default::default()
            });
            cfg.ControlMask |= flag;
            cfg.StateMask |= flag;
            check(SetProcessInformation(
                h,
                ProcessPowerThrottling,
                (&raw const cfg).cast(),
                size_of_val(&cfg) as u32,
            ))
        },
    );
    match cpu {
        Cpu::Mask(mask) => ensure(
            Setting::Affinity,
            "相关性",
            &|| {
                let (mut p, mut s) = (0, 0);
                check(GetProcessAffinityMask(h, &mut p, &mut s))?;
                if s & mask == 0 {
                    return Err(io::Error::other("目标不可用"));
                }
                Ok(p == mask)
            },
            &|| check(SetProcessAffinityMask(h, mask)),
        ),
        Cpu::Set(id, _) => ensure(
            Setting::Affinity,
            "CPU 集",
            &|| {
                let mut current = 0;
                let mut count = 0;
                if GetProcessDefaultCpuSets(h, &mut current, 1, &mut count) == 0
                    && GetLastError() != ERROR_INSUFFICIENT_BUFFER
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(count == 1 && current == id)
            },
            &|| check(SetProcessDefaultCpuSets(h, &id, 1)),
        ),
        Cpu::Unknown => errors.push((Setting::Affinity, "无法获取处理器".into())),
    }
    (changed, errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_eco_is_optional() {
        let cpu = Cpu::Mask(1 << 31);
        let (state, detail) = summarize(cpu, &[(Setting::Efficiency, "效能模式写入错误 1".into())]);
        assert_eq!(state, "已优化");
        assert!(detail.contains("CPU31") && detail.contains("效能模式写入错误 1"));
        for setting in [Setting::Priority, Setting::Affinity] {
            assert_ne!(summarize(cpu, &[(setting, "失败".into())]).0, "已优化");
        }
    }
    #[test]
    fn names() {
        assert_eq!(
            match_name(&"sgUardSvc64.exe".encode_utf16().collect::<Vec<_>>()),
            Some(2)
        );
        assert_eq!(
            match_name(&"SGuard64.exe.bak".encode_utf16().collect::<Vec<_>>()),
            None
        )
    }
    #[test]
    fn validate_child() {
        use std::process::{Command, Stdio};
        let folder = std::env::current_dir()
            .unwrap()
            .join("target")
            .join("test-child");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(NAMES[0]);
        std::fs::copy(std::env::current_exe().unwrap(), &file).unwrap();
        let mut child = Command::new(&file)
            .args(["--exact", "process::tests::idle_child", "--ignored"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let cpu = Cpu::detect();
        let pid = child.id();
        let found = scan().unwrap().contains(&(0, pid));
        let first = inspect(0, pid, cpu, true);
        let second = inspect(0, pid, cpu, true);
        let mismatch = inspect(1, pid, cpu, true);
        drop(child.stdin.take());
        child.wait().unwrap();
        std::fs::remove_file(&file).unwrap();
        println!("{cpu:?}: {first:?} {second:?}");
        assert!(found);
        assert_eq!(mismatch.state, "失败");
        assert_ne!(first.start, 0);
        assert!(first.changed);
        assert!(!second.changed);
        assert_eq!(first.detail, second.detail);
        assert_eq!(first.state, "已优化");
        assert_eq!(second.state, "已优化");
    }
    #[test]
    #[ignore]
    fn idle_child() {
        let mut s = String::new();
        let _ = std::io::stdin().read_line(&mut s);
    }
}
