//! Windows shell icons (the same ones Explorer / Everything show) as RGBA pixels.
use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const SIZE: usize = 32;

/// `name`: a real path (real=true) or a file name / extension used only for its type (real=false).
pub fn load(name: &str, dir: bool, real: bool) -> Option<(usize, Vec<u8>)> {
    unsafe {
        let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let mut sfi = SHFILEINFOW::default();
        let mut flags = SHGFI_ICON | SHGFI_LARGEICON;
        let attr = if dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
        if !real { flags |= SHGFI_USEFILEATTRIBUTES; }
        let r = SHGetFileInfoW(PCWSTR(w.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attr.0), Some(&mut sfi), std::mem::size_of::<SHFILEINFOW>() as u32, flags);
        if r == 0 || sfi.hIcon.is_invalid() { return None; }
        let mut ii = ICONINFO::default();
        let ok = GetIconInfo(sfi.hIcon, &mut ii).is_ok();
        let mut out = None;
        if ok && !ii.hbmColor.is_invalid() {
            let mut bm = BITMAP::default();
            GetObjectW(ii.hbmColor.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void));
            let (bw, bh) = (bm.bmWidth, bm.bmHeight);
            let bmi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: bw, biHeight: -bh, biPlanes: 1, biBitCount: 32, biCompression: 0, ..Default::default() }, ..Default::default() };
            let mut buf = vec![0u8; (bw * bh * 4) as usize];
            let hdc = GetDC(None);
            let got = GetDIBits(hdc, ii.hbmColor, 0, bh as u32, Some(buf.as_mut_ptr() as *mut c_void), &mut { bmi }, DIB_RGB_COLORS);
            ReleaseDC(None, hdc);
            if got > 0 && bw == bh && bw > 0 {
                let opaque_zero = buf.chunks_exact(4).all(|p| p[3] == 0);
                for p in buf.chunks_exact_mut(4) { p.swap(0, 2); if opaque_zero { p[3] = 255; } }
                out = Some((bw as usize, buf));
            }
        }
        if !ii.hbmColor.is_invalid() { let _ = DeleteObject(ii.hbmColor.into()); }
        if !ii.hbmMask.is_invalid() { let _ = DeleteObject(ii.hbmMask.into()); }
        let _ = DestroyIcon(sfi.hIcon);
        out
    }
}
