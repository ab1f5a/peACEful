#![windows_subsystem = "windows"]
mod installer;
mod paths;
#[cfg(not(test))]
#[allow(dead_code)]
mod startup;
use std::{fs, io, os::windows::ffi::OsStrExt, path::Path};
use windows::{
    core::{Interface, PCWSTR},
    Win32::{
        System::Com::*,
        UI::Shell::{IShellLinkW, ShellLink},
    },
};
use windows_sys::{core::w, Win32::UI::WindowsAndMessaging::*};

static APP: &[u8] = include_bytes!("../target/package/peACEful.exe");
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}
struct Com;
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn deploy(exe: &Path, desktop: &Path) -> Result<()> {
    paths::write_exe(exe, APP)?;
    let source = wide(exe);
    let folder = wide(exe.parent().unwrap());
    let shortcut = desktop.join("peACEful.lnk");
    // Stage the shortcut with a fresh filename before replacing an existing link.
    let tmp = desktop.join(format!("peACEful-{}.lnk", std::process::id()));
    if tmp.try_exists()? {
        return Err(io::Error::other("临时快捷方式已存在").into());
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _guard = Com;
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(PCWSTR(source.as_ptr()))?;
        link.SetWorkingDirectory(PCWSTR(folder.as_ptr()))?;
        link.SetIconLocation(PCWSTR(source.as_ptr()), 0)?;
        link.cast::<IPersistFile>()?
            .Save(PCWSTR(wide(&tmp).as_ptr()), true)?;
    }
    if let Err(e) = fs::rename(&tmp, &shortcut) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}
fn main() {
    if let Err(error) = installer::run() {
        let s: Vec<u16> = format!("安装程序无法启动\n{error}")
            .encode_utf16()
            .chain([0])
            .collect();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                s.as_ptr(),
                w!("peACEful 安装程序"),
                MB_ICONERROR,
            );
        }
    }
}

#[test]
fn isolated_deploy() -> Result<()> {
    let root = std::env::current_dir()?.join("target").join("部署验证");
    let desktop = root.join("测试桌面");
    fs::create_dir_all(&desktop)?;
    let exe = root
        .join("Program Files")
        .join("peACEful")
        .join("peACEful.exe");
    deploy(&exe, &desktop)?;
    deploy(&exe, &desktop)?;
    assert_eq!(fs::read(&exe)?.as_slice(), APP);
    assert!(desktop.join("peACEful.lnk").is_file());
    println!("{} bytes extracted to {}", APP.len(), exe.display());
    Ok(())
}
