use crate::{
    process::{self, Cpu, Event, NAMES},
    wide,
};
use std::{collections::VecDeque, io, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    System::{Registry::*, SystemInformation::GetLocalTime},
};

pub const INTERVALS: [u32; 6] = [5, 10, 30, 60, 120, 300];
const KEY: &str = r"Software\peACEful";

pub fn dword(path: &str, name: &str) -> Option<u32> {
    let mut value = 0u32;
    unsafe {
        (RegGetValueW(
            HKEY_CURRENT_USER,
            wide(path).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut 4,
        ) == 0)
            .then_some(value)
    }
}
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub struct Prefs {
    pub interval: u32,
    pub auto: bool,
    pub runs: u64,
    pub optimized: u64,
    last: u64,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            interval: 30,
            auto: true,
            runs: 0,
            optimized: 0,
            last: 0,
        }
    }
}
impl Prefs {
    fn load() -> Self {
        let read = |s: &str| unsafe {
            let mut val = 0u64;
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(KEY).as_ptr(),
                wide(s).as_ptr(),
                RRF_RT_REG_QWORD,
                null_mut(),
                (&raw mut val).cast(),
                &mut 8,
            );
            val
        };
        let interval = read("Interval") as u32;
        Self {
            interval: if INTERVALS.contains(&interval) {
                interval
            } else {
                30
            },
            auto: read("Paused") == 0,
            runs: read("Runs"),
            optimized: read("Optimized"),
            last: read("LastTray"),
        }
    }
    fn save(&self) -> io::Result<()> {
        for (key, value) in [
            ("Interval", self.interval as u64),
            ("Paused", (!self.auto) as u64),
            ("Runs", self.runs),
            ("Optimized", self.optimized),
            ("LastTray", self.last),
        ] {
            let err = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    wide(KEY).as_ptr(),
                    wide(key).as_ptr(),
                    REG_QWORD,
                    (&raw const value).cast(),
                    8,
                )
            };
            if err != 0 {
                return Err(io::Error::from_raw_os_error(err as _));
            }
        }
        Ok(())
    }
}

pub struct State {
    pub prefs: Prefs,
    pub cpu: Cpu,
    pub events: Vec<Event>,
    pub logs: VecDeque<String>,
    pub error: Option<String>,
}
impl State {
    pub fn new() -> Self {
        let mut s = Self {
            prefs: Prefs::load(),
            cpu: Cpu::detect(),
            events: vec![],
            logs: VecDeque::new(),
            error: None,
        };
        s.log(format!(
            "监控已启动  ·  {}  ·  每 {} 秒检查",
            s.cpu.label(),
            s.prefs.interval
        ));
        s
    }
    pub fn log(&mut self, msg: impl AsRef<str>) {
        let mut t = SYSTEMTIME::default();
        unsafe { GetLocalTime(&mut t) }
        if self.logs.len() >= 200 {
            self.logs.pop_back();
        }
        self.logs.push_front(format!(
            "{:02}:{:02}:{:02}  {}",
            t.wHour,
            t.wMinute,
            t.wSecond,
            msg.as_ref()
        ))
    }
    pub fn save(&mut self) {
        if let Err(e) = self.prefs.save() {
            self.log(format!("无法保存设置  {e}"))
        }
    }
    pub fn poll(&mut self, force: bool) {
        match process::scan() {
            Ok(ids) => {
                if self.error.take().is_some() {
                    self.log("已恢复进程检测")
                }
                let events: Vec<_> = ids
                    .into_iter()
                    .map(|(i, id)| process::inspect(i, id, self.cpu, self.prefs.auto || force))
                    .collect();
                let before = self.prefs;
                self.record(events, force);
                if self.prefs != before {
                    self.save()
                }
            }
            Err(e) => {
                let msg = format!("进程检测失败  {e}");
                if self.error.as_ref() != Some(&msg) {
                    self.log(&msg);
                    self.error = Some(msg)
                }
            }
        }
    }
    fn record(&mut self, events: Vec<Event>, force: bool) {
        if let Some(time) = events
            .iter()
            .filter(|e| e.index == 0 && e.start != 0)
            .map(|e| e.start)
            .max()
        {
            if self.prefs.last != time {
                self.prefs.last = time;
                self.prefs.runs = self.prefs.runs.saturating_add(1);
                self.log("检测到 ACE 启动")
            }
        }
        let old = std::mem::take(&mut self.events);
        for e in &old {
            if !events.iter().any(|n| n.pid == e.pid && n.index == e.index) {
                self.log(format!("{}  已退出", NAMES[e.index]))
            }
        }
        if force && events.is_empty() {
            self.log("立即优化  ·  未发现目标进程")
        }
        for e in &events {
            if e.changed && e.state == "已优化" {
                self.prefs.optimized = self.prefs.optimized.saturating_add(1)
            }
            if force
                || (e.changed && e.state == "已优化")
                || !old.iter().any(|p| {
                    p.pid == e.pid
                        && p.index == e.index
                        && p.start == e.start
                        && p.state == e.state
                        && p.detail == e.detail
                })
            {
                let action = if e.state == "已优化" && !e.changed {
                    "无需修改"
                } else {
                    e.state
                };
                self.log(format!("{}  {action}  {}", NAMES[e.index], e.detail));
            }
        }
        self.events = events;
    }
    pub fn status(&self, i: usize) -> &str {
        if self.error.is_some() {
            return "未知";
        }
        self.events
            .iter()
            .filter(|e| e.index == i)
            .map(|e| e.state)
            .max_by_key(|s| match *s {
                "失败" => 3,
                "部分成功" => 2,
                "已检测" => 1,
                _ => 0,
            })
            .unwrap_or("未运行")
    }
    pub fn snapshot(&self) -> String {
        let p = &self.prefs;
        let mut lines = vec![
            p.runs.to_string(),
            p.optimized.to_string(),
            self.cpu.label(),
            format!("{} 秒", p.interval),
            if self.error.is_some() {
                "检测异常"
            } else if !p.auto {
                "已暂停自动优化"
            } else {
                "正在监控"
            }
            .into(),
        ];
        lines.extend((0..3).map(|i| self.status(i).to_owned()));
        lines.extend(self.logs.iter().cloned());
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn record_and_cap() {
        let mut s = State::new();
        s.prefs = Prefs::default();
        let mut ev: Vec<Event> = (0..3)
            .map(|index| Event {
                index,
                pid: index as u32 + 7,
                start: 8,
                state: "已优化",
                detail: "最低 · CPU31 · 效能模式写入错误 1".into(),
                changed: true,
            })
            .collect();
        s.record(ev.clone(), false);
        for e in &mut ev {
            e.changed = false
        }
        let n = s.logs.len();
        assert!(s.logs[0].contains("效能模式写入错误 1"));
        assert_eq!(s.status(0), "已优化");
        s.record(ev.clone(), false);
        assert_eq!(s.logs.len(), n);
        assert_eq!(s.prefs.runs, 1);
        assert_eq!(s.prefs.optimized, 3);
        ev[0].start = 9;
        ev[0].state = "部分成功";
        ev[0].changed = true;
        s.record(ev, false);
        assert_eq!(s.prefs.runs, 2);
        assert_eq!(s.prefs.optimized, 3);
        for i in 0..220 {
            s.log(i.to_string())
        }
        assert_eq!(s.logs.len(), 200);
        assert!(s.logs[0].ends_with("219"))
    }
}
