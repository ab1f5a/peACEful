use std::{
    ffi::OsString,
    fs,
    io::{self, Write},
    os::windows::{ffi::OsStringExt, fs::MetadataExt},
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
    System::Com::CoTaskMemFree,
    UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath},
};

pub fn folder(id: &windows_sys::core::GUID) -> io::Result<PathBuf> {
    unsafe {
        let mut p = null_mut();
        let hr = SHGetKnownFolderPath(id, 0, null_mut(), &mut p);
        if hr < 0 {
            return Err(io::Error::from_raw_os_error(hr));
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1
        }
        let dir = OsString::from_wide(std::slice::from_raw_parts(p, n));
        CoTaskMemFree(p.cast());
        Ok(dir.into())
    }
}
pub fn installed() -> io::Result<PathBuf> {
    Ok(folder(&FOLDERID_ProgramFiles)?
        .join("peACEful")
        .join("peACEful.exe"))
}

pub fn write_exe(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = target
        .parent()
        .ok_or_else(|| io::Error::other("无效路径"))?;
    fs::create_dir_all(dir)?;
    if dir.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("安装目录为重解析点，请使用普通文件夹"));
    }
    if let Ok(info) = target.symlink_metadata() {
        if info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other("目标是链接，无法覆盖"));
        }
        if fs::read(target)? == bytes {
            return Ok(());
        }
    }
    let temp = dir.join(format!("peACEful-{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if fs::read(&temp)? != bytes {
            return Err(io::Error::other("本体校验失败"));
        }
        fs::rename(&temp, target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
