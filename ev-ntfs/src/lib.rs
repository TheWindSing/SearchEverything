//! NTFS MFT / USN-journal reader. Windows only: on macOS this crate is empty (the app walks folders and uses FSEvents instead).
#![cfg(windows)]
//! NTFS fast path: enumerate the whole Master File Table in seconds (FSCTL_ENUM_USN_DATA) and follow the USN
//! change journal for live updates. Needs an elevated process (or a service) to open the raw volume.
use ev_index::{Index, DIR, SIZE_UNKNOWN};
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::DeviceIoControl;

const FSCTL_ENUM_USN_DATA: u32 = 0x0009_00B3;
const FSCTL_QUERY_USN_JOURNAL: u32 = 0x0009_00F4;
const FSCTL_READ_USN_JOURNAL: u32 = 0x0009_00BB;
const REASON_CREATE: u32 = 0x100;
const REASON_DELETE: u32 = 0x200;
const REASON_RENAME_NEW: u32 = 0x2000;
const REASON_CLOSE: u32 = 0x8000_0000;

/// file reference number (record number) -> index id. A dense Vec<u32> (4 bytes per MFT record) instead of a HashMap.
#[derive(Default)]
pub struct FrnMap { v: Vec<u32>, far: HashMap<u64, u32> }
impl FrnMap {
    const LIM: u64 = 1 << 27;
    pub fn get(&self, k: &u64) -> Option<u32> {
        if *k < Self::LIM { self.v.get(*k as usize).copied().filter(|x| *x != u32::MAX) } else { self.far.get(k).copied() }
    }
    pub fn insert(&mut self, k: u64, id: u32) {
        if k < Self::LIM {
            let i = k as usize;
            if i >= self.v.len() { self.v.resize(i + 1, u32::MAX); }
            self.v[i] = id;
        } else { self.far.insert(k, id); }
    }
    pub fn remove(&mut self, k: &u64) -> Option<u32> {
        if *k < Self::LIM { let r = self.get(k); if r.is_some() { self.v[*k as usize] = u32::MAX; } r } else { self.far.remove(k) }
    }
    pub fn compact(&mut self) { self.v.shrink_to_fit(); }
}

pub struct Volume {
    h: HANDLE,
    pub letter: char,
    pub frn_to_id: FrnMap,
    pub journal_id: u64,
    pub next_usn: i64,
    pub root_id: u32,
}
impl Drop for Volume { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.h); } } }

pub enum Change { Created { frn: u64, parent: u64, name: String, dir: bool }, Deleted { frn: u64 }, Renamed { frn: u64, parent: u64, name: String } }

fn ioctl(h: HANDLE, code: u32, inp: &[u8], out: &mut [u8]) -> Result<u32, String> {
    let mut got = 0u32;
    unsafe {
        DeviceIoControl(h, code, Some(inp.as_ptr() as *const c_void), inp.len() as u32,
            Some(out.as_mut_ptr() as *mut c_void), out.len() as u32, Some(&mut got), None)
            .map_err(|e| format!("{e}"))?;
    }
    Ok(got)
}
fn u64at(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }
fn u32at(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn u16at(b: &[u8], o: usize) -> u16 { u16::from_le_bytes(b[o..o + 2].try_into().unwrap()) }

impl Volume {
    pub fn open(letter: char) -> Result<Volume, String> {
        let path: Vec<u16> = format!("\\\\.\\{}:", letter).encode_utf16().chain(Some(0)).collect();
        let h = unsafe {
            CreateFileW(PCWSTR(path.as_ptr()), 0x8000_0000 /*GENERIC_READ*/, FILE_SHARE_READ | FILE_SHARE_WRITE, None,
                OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
        }.map_err(|e| format!("cannot open volume {letter}: ({e}); the MFT fast path needs an Administrator terminal or the service"))?;
        Ok(Volume { h, letter, frn_to_id: FrnMap::default(), journal_id: 0, next_usn: 0, root_id: u32::MAX })
    }

    /// Read every file/folder name of the volume into `ix`. Returns the number of entries added.
    pub fn scan_into(&mut self, ix: &mut Index, source: u8) -> Result<usize, String> {
        ix.begin_build();
        // journal position first, so changes made during the scan are not lost
        let mut q = [0u8; 80];
        ioctl(self.h, FSCTL_QUERY_USN_JOURNAL, &[], &mut q).map_err(|e| format!("journal query failed: {e}"))?;
        self.journal_id = u64at(&q, 0);
        self.next_usn = u64at(&q, 16) as i64;

        let root = ix.push(&format!("{}:\\", self.letter), u32::MAX, 0, 0, DIR, source);
        self.root_id = root;
        let start = ix.entries.len();
        let mut parents: Vec<(u32, u64)> = Vec::new(); // (entry id, parent frn)
        let mut med = [0u8; 24];
        let high = i64::MAX.to_le_bytes();
        med[16..24].copy_from_slice(&high);
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let got = match ioctl(self.h, FSCTL_ENUM_USN_DATA, &med, &mut buf) { Ok(g) => g as usize, Err(_) => break }; // ERROR_HANDLE_EOF ends the loop
            if got <= 8 { break; }
            med[0..8].copy_from_slice(&buf[0..8]);
            let mut pos = 8;
            while pos + 60 <= got {
                let len = u32at(&buf, pos) as usize;
                if len == 0 || pos + len > got { break; }
                if u16at(&buf, pos + 4) == 2 {
                    let frn = u64at(&buf, pos + 8) & 0x0000_FFFF_FFFF_FFFF;
                    let par = u64at(&buf, pos + 16) & 0x0000_FFFF_FFFF_FFFF;
                    let attrs = u32at(&buf, pos + 52);
                    let nlen = u16at(&buf, pos + 56) as usize;
                    let noff = u16at(&buf, pos + 58) as usize;
                    let w: Vec<u16> = buf[pos + noff..pos + noff + nlen].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                    let name = String::from_utf16_lossy(&w);
                    let fl = (if attrs & 0x10 != 0 { DIR } else { 0 }) | SIZE_UNKNOWN;
                    let id = ix.push(&name, u32::MAX, 0, 0, fl, source);
                    self.frn_to_id.insert(frn, id);
                    parents.push((id, par));
                }
                pos += len;
            }
        }
        for (id, par) in &parents {
            ix.entries[*id as usize].parent = self.frn_to_id.get(par).unwrap_or(root);
        }
        self.frn_to_id.compact();
        Ok(ix.entries.len() - start)
    }

    /// Changes since the last call (non-blocking). Call in a loop with a short sleep.
    pub fn poll(&mut self) -> Result<Vec<Change>, String> {
        let mut rd = [0u8; 40];
        rd[0..8].copy_from_slice(&self.next_usn.to_le_bytes());
        rd[8..12].copy_from_slice(&(REASON_CREATE | REASON_DELETE | REASON_RENAME_NEW | REASON_CLOSE).to_le_bytes());
        rd[32..40].copy_from_slice(&self.journal_id.to_le_bytes());
        let mut buf = vec![0u8; 1 << 16];
        let got = ioctl(self.h, FSCTL_READ_USN_JOURNAL, &rd, &mut buf)? as usize;
        if got < 8 { return Ok(vec![]); }
        self.next_usn = u64at(&buf, 0) as i64;
        let mut out = Vec::new();
        let mut pos = 8;
        while pos + 60 <= got {
            let len = u32at(&buf, pos) as usize;
            if len == 0 || pos + len > got { break; }
            let frn = u64at(&buf, pos + 8) & 0x0000_FFFF_FFFF_FFFF;
            let par = u64at(&buf, pos + 16) & 0x0000_FFFF_FFFF_FFFF;
            let reason = u32at(&buf, pos + 40);
            let attrs = u32at(&buf, pos + 52);
            let nlen = u16at(&buf, pos + 56) as usize;
            let noff = u16at(&buf, pos + 58) as usize;
            let w: Vec<u16> = buf[pos + noff..pos + noff + nlen].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let name = String::from_utf16_lossy(&w);
            if reason & REASON_DELETE != 0 { out.push(Change::Deleted { frn }); }
            else if reason & REASON_CREATE != 0 { out.push(Change::Created { frn, parent: par, name, dir: attrs & 0x10 != 0 }); }
            else if reason & REASON_RENAME_NEW != 0 { out.push(Change::Renamed { frn, parent: par, name }); }
            pos += len;
        }
        Ok(out)
    }

    pub fn apply(&mut self, ix: &mut Index, source: u8, ch: Change) {
        match ch {
            Change::Created { frn, parent, name, dir } => {
                let p = self.frn_to_id.get(&parent).unwrap_or(self.root_id);
                let id = ix.push(&name, p, 0, 0, (if dir { DIR } else { 0 }) | SIZE_UNKNOWN, source);
                self.frn_to_id.insert(frn, id);
            }
            Change::Deleted { frn } => { if let Some(id) = self.frn_to_id.remove(&frn) { ix.remove(id); } }
            Change::Renamed { frn, parent, name } => {
                let p = self.frn_to_id.get(&parent).unwrap_or(self.root_id);
                if let Some(id) = self.frn_to_id.get(&frn) { ix.rename(id, &name, p); }
            }
        }
    }
}
