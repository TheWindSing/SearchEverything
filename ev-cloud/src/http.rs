//! Minimal HTTPS client. On Windows it uses the operating system's own WinHTTP (system certificates, proxy settings,
//! no bundled TLS stack: that alone saves about 1.5 MB of program size and memory). Other systems use `ureq`.
use serde_json::Value;

fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { o.push(b as char) } else { o.push_str(&format!("%{b:02X}")) }
    }
    o
}
fn form_body(f: &[(&str, &str)]) -> String { f.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&") }

/// GET `url` (query pairs are appended and percent-encoded), optional bearer token, JSON answer.
pub fn get_json(url: &str, query: &[(&str, &str)], bearer: Option<&str>) -> Result<Value, String> {
    let mut u = url.to_string();
    if !query.is_empty() { u.push(if u.contains('?') { '&' } else { '?' }); u.push_str(&form_body(query)); }
    let mut h = String::new();
    if let Some(b) = bearer { h.push_str(&format!("Authorization: {b}\r\n")); }
    parse(request("GET", &u, &h, &[])?)
}
pub fn post_form(url: &str, form: &[(&str, &str)]) -> Result<Value, String> {
    parse(request("POST", url, "Content-Type: application/x-www-form-urlencoded\r\n", form_body(form).as_bytes())?)
}
pub fn post_json(url: &str, bearer: &str, body: &Value) -> Result<Value, String> {
    parse(request("POST", url, &format!("Authorization: {bearer}\r\nContent-Type: application/json\r\n"), body.to_string().as_bytes())?)
}
fn parse((code, body): (u16, Vec<u8>)) -> Result<Value, String> {
    if code >= 400 { return Err(format!("HTTP {code}: {}", String::from_utf8_lossy(&body).chars().take(300).collect::<String>())); }
    serde_json::from_slice(&body).map_err(|e| e.to_string())
}

/// GET a large file into `part`, continuing after the bytes already there. `tick(bytes so far)` returns false to stop.
#[cfg(windows)]
pub fn download(url: &str, part: &std::path::Path, total: u64, tick: &mut dyn FnMut(u64) -> bool) -> Result<(), String> {
    use std::ffi::c_void;
    use std::io::Write;
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::*;
    let w = |s: &str| -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() };
    let rest = url.strip_prefix("https://").ok_or("only https is supported")?;
    let (host, path) = rest.split_at(rest.find('/').ok_or("bad address")?);
    struct H(*mut c_void);
    impl Drop for H { fn drop(&mut self) { if !self.0.is_null() { unsafe { let _ = WinHttpCloseHandle(self.0); } } } }
    let mut have = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    unsafe {
        let ses = H(WinHttpOpen(PCWSTR(w("SearchEverything").as_ptr()), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
        if ses.0.is_null() { return Err("WinHTTP open failed".into()); }
        let _ = WinHttpSetTimeouts(ses.0, 15_000, 15_000, 60_000, 60_000);
        let con = H(WinHttpConnect(ses.0, PCWSTR(w(host).as_ptr()), 443, 0));
        if con.0.is_null() { return Err(format!("cannot connect to {host}")); }
        let req = H(WinHttpOpenRequest(con.0, PCWSTR(w("GET").as_ptr()), PCWSTR(w(path).as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if req.0.is_null() { return Err("WinHTTP request failed".into()); }
        let hw: Vec<u16> = format!("Range: bytes={have}-\r\n").encode_utf16().collect();
        WinHttpSendRequest(req.0, if have > 0 { Some(&hw[..]) } else { None }, None, 0, 0, 0).map_err(|e| format!("send failed: {e}"))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|e| format!("no response: {e}"))?;
        let (mut code, mut len) = (0u32, 4u32);
        WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut u32 as *mut c_void), &mut len, std::ptr::null_mut()).map_err(|e| format!("bad response: {e}"))?;
        if code == 200 { have = 0; } else if code != 206 { return Err(format!("the server answered {code}")); }
        let mut f = std::fs::OpenOptions::new().create(true).write(true).append(code == 206).truncate(code == 200).open(part).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let mut n = 0u32;
            WinHttpReadData(req.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut n).map_err(|e| format!("connection lost: {e}"))?;
            if n == 0 { break; }
            f.write_all(&buf[..n as usize]).map_err(|e| format!("cannot write the file: {e}"))?;
            have += n as u64;
            if have > total { return Err("the file is larger than expected".into()); }
            if !tick(have) { return Err("stopped".into()); }
        }
    }
    if have == total { Ok(()) } else { Err(format!("the file ended early ({have} of {total} bytes)")) }
}

#[cfg(windows)]
fn request(method: &str, url: &str, headers: &str, body: &[u8]) -> Result<(u16, Vec<u8>), String> {
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::*;
    let w = |s: &str| -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() };
    let rest = url.strip_prefix("https://").ok_or("only https is supported")?;
    let (hostport, path) = match rest.find('/') { Some(i) => (&rest[..i], &rest[i..]), None => (rest, "/") };
    let (host, port) = match hostport.rsplit_once(':') { Some((h, p)) => (h, p.parse::<u16>().unwrap_or(443)), None => (hostport, 443) };
    struct H(*mut c_void);
    impl Drop for H { fn drop(&mut self) { if !self.0.is_null() { unsafe { let _ = WinHttpCloseHandle(self.0); } } } }
    unsafe {
        let ses = H(WinHttpOpen(PCWSTR(w("SearchEverything").as_ptr()), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
        if ses.0.is_null() { return Err("WinHTTP open failed".into()); }
        let _ = WinHttpSetTimeouts(ses.0, 15_000, 15_000, 60_000, 180_000);
        let con = H(WinHttpConnect(ses.0, PCWSTR(w(host).as_ptr()), port, 0));
        if con.0.is_null() { return Err(format!("cannot connect to {host}")); }
        let req = H(WinHttpOpenRequest(con.0, PCWSTR(w(method).as_ptr()), PCWSTR(w(path).as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if req.0.is_null() { return Err("WinHTTP request failed".into()); }
        let hw: Vec<u16> = headers.encode_utf16().collect();
        let hs = if hw.is_empty() { None } else { Some(&hw[..]) };
        let (bp, bl) = if body.is_empty() { (None, 0u32) } else { (Some(body.as_ptr() as *const c_void), body.len() as u32) };
        WinHttpSendRequest(req.0, hs, bp, bl, bl, 0).map_err(|e| format!("send failed: {e}"))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|e| format!("no response: {e}"))?;
        let mut code: u32 = 0;
        let mut len = 4u32;
        WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut u32 as *mut c_void), &mut len, std::ptr::null_mut())
            .map_err(|e| format!("bad response: {e}"))?;
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut n = 0u32;
            WinHttpReadData(req.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut n).map_err(|e| format!("read failed: {e}"))?;
            if n == 0 { break; }
            out.extend_from_slice(&buf[..n as usize]);
        }
        Ok((code as u16, out))
    }
}

#[cfg(not(windows))]
fn request(method: &str, url: &str, headers: &str, body: &[u8]) -> Result<(u16, Vec<u8>), String> {
    use std::io::Read;
    let mut r = ureq::request(method, url);
    for l in headers.split("\r\n").filter(|l| !l.is_empty()) { if let Some((k, v)) = l.split_once(": ") { r = r.set(k, v); } }
    let resp = match if body.is_empty() { r.call() } else { r.send_bytes(body) } {
        Ok(x) => x,
        Err(ureq::Error::Status(_, x)) => x,
        Err(e) => return Err(e.to_string()),
    };
    let code = resp.status();
    let mut v = Vec::new();
    resp.into_reader().read_to_end(&mut v).map_err(|e| e.to_string())?;
    Ok((code, v))
}

/// GET a large file into `part`, continuing after the bytes already there. `tick(bytes so far)` returns false to stop.
#[cfg(not(windows))]
pub fn download(url: &str, part: &std::path::Path, total: u64, tick: &mut dyn FnMut(u64) -> bool) -> Result<(), String> {
    use std::io::{Read, Write};
    if !url.starts_with("https://") { return Err("only https is supported".into()); }
    let mut have = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    let mut r = ureq::get(url).set("User-Agent", "SearchEverything");
    if have > 0 { r = r.set("Range", &format!("bytes={have}-")); }
    let resp = r.call().map_err(|e| e.to_string())?;
    let more = resp.status() == 206;
    if !more { have = 0; }
    let mut f = std::fs::OpenOptions::new().create(true).write(true).append(more).truncate(!more).open(part).map_err(|e| e.to_string())?;
    let (mut rd, mut buf) = (resp.into_reader(), vec![0u8; 256 * 1024]);
    loop {
        let n = rd.read(&mut buf).map_err(|e| format!("connection lost: {e}"))?;
        if n == 0 { break; }
        f.write_all(&buf[..n]).map_err(|e| format!("cannot write the file: {e}"))?;
        have += n as u64;
        if have > total { return Err("the file is larger than expected".into()); }
        if !tick(have) { return Err("stopped".into()); }
    }
    if have == total { Ok(()) } else { Err(format!("the file ended early ({have} of {total} bytes)")) }
}
