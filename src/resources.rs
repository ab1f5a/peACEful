// Build helper. Only the two stamped GUI executables are distributed.
use std::{io, os::windows::ffi::OsStrExt, path::PathBuf};
use windows_sys::Win32::System::LibraryLoader::*;

fn word(b: &mut Vec<u8>, x: u16) {
    b.extend(x.to_le_bytes())
}
fn dword(b: &mut Vec<u8>, x: u32) {
    b.extend(x.to_le_bytes())
}
fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}
fn align(b: &mut Vec<u8>) {
    while b.len() % 4 != 0 {
        b.push(0)
    }
}
fn block(name: &str, data: &[u8], text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0, 0];
    word(&mut b, (data.len() / if text { 2 } else { 1 }) as u16);
    word(&mut b, text as _);
    b.extend(utf16(name));
    align(&mut b);
    b.extend(data);
    for child in children {
        align(&mut b);
        b.extend(child)
    }
    let n = b.len() as u16;
    b[..2].copy_from_slice(&n.to_le_bytes());
    b
}
fn version(setup: bool) -> Vec<u8> {
    let info = [
        0xfeef04bd_u32,
        0x10000,
        0x10000,
        0x30000,
        0x10000,
        0x30000,
        63,
        0,
        0x40004,
        1,
        0,
        0,
        0,
    ];
    let values = [
        (
            "FileDescription",
            if setup {
                "peACEful 安装程序"
            } else {
                "peACEful 进程管理"
            },
        ),
        ("FileVersion", env!("CARGO_PKG_VERSION")),
        ("ProductVersion", env!("CARGO_PKG_VERSION")),
        ("ProductName", "peACEful"),
        (
            "OriginalFilename",
            if setup {
                "peACEful-Setup.exe"
            } else {
                "peACEful.exe"
            },
        ),
    ];
    let strings: Vec<_> = values
        .into_iter()
        .map(|(k, v)| block(k, &utf16(v), true, &[]))
        .collect();
    block(
        "VS_VERSION_INFO",
        &info
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>(),
        false,
        &[
            block(
                "StringFileInfo",
                &[],
                true,
                &[block("080404B0", &[], true, &strings)],
            ),
            block(
                "VarFileInfo",
                &[],
                true,
                &[block("Translation", &[4, 8, 176, 4], false, &[])],
            ),
        ],
    )
}

// Supersampled two-tone leaf with a curved, contrasting midrib.
fn leaf(n: u32) -> Vec<u8> {
    let mask = n.div_ceil(32) * 4 * n;
    let mut bytes = vec![];
    for v in [40, n, n * 2, 0x00200001, 0, n * n * 4, 0, 0, 0, 0] {
        dword(&mut bytes, v)
    }
    for y in (0..n).rev() {
        for x in 0..n {
            let mut rgb = [0u32; 3];
            let mut a = 0;
            for i in 0..8 {
                for j in 0..8 {
                    let x = (x as f64 + (i as f64 + 0.5) / 8.) / n as f64;
                    let y = (y as f64 + (j as f64 + 0.5) / 8.) / n as f64;
                    let u = (x - y + 0.72) / 1.56;
                    let v = x + y - 1.01;
                    let radius = ((1. - u) * u.max(0.).sqrt()).max(0.);
                    let vein = v + 0.12 * (u * 3.14).sin();
                    let fill = if (-0.12..0.75).contains(&u) && vein.abs() < (0.058 - 0.07 * u) {
                        if u < 0.04 {
                            [2, 132, 93]
                        } else {
                            [228, 255, 224]
                        }
                    } else if (0.0..1.0).contains(&u) && v < 1.05 * radius && v > -1.49 * radius {
                        if vein > 0.0 {
                            [5, 142 + (u * 32.) as u32, 103]
                        } else {
                            [48 + (u * 80.) as u32, 199 + (u * 31.) as u32, 120]
                        }
                    } else {
                        continue;
                    };
                    for c in 0..3 {
                        rgb[c] += fill[c]
                    }
                    a += 1;
                }
            }
            for c in [2, 1, 0] {
                bytes.push((rgb[c] / a.max(1)) as u8)
            }
            bytes.push((a * 255 / 64) as u8);
        }
    }
    bytes.resize(bytes.len() + mask as usize, 0);
    bytes
}

fn main() -> io::Result<()> {
    let file = PathBuf::from(std::env::args_os().nth(1).expect("target EXE"));
    let setup = file
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .ends_with("-Setup");
    let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let handle = unsafe { BeginUpdateResourceW(path.as_ptr(), 0) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    let add = |ty: usize, id: usize, bytes: &[u8]| unsafe {
        if UpdateResourceW(
            handle,
            ty as _,
            id as _,
            0,
            bytes.as_ptr().cast(),
            bytes.len() as _,
        ) == 0
        {
            panic!("resource {ty}: {}", io::Error::last_os_error())
        }
    };
    let sizes = [16, 20, 24, 32, 40, 48, 64, 96];
    let mut group = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    for (i, n) in sizes.into_iter().enumerate() {
        let data = leaf(n);
        group.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        dword(&mut group, data.len() as _);
        word(&mut group, (i + 1) as _);
        add(3, i + 1, &data);
    }
    add(14, 1, &group);
    add(16, 1, &version(setup));
    add(24, 1, include_bytes!("../app.manifest"));
    if unsafe { EndUpdateResourceW(handle, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
