//! EmbeddingGemma 2 in a private llama.cpp helper process, reachable from this PC only (127.0.0.1, random port and key).
use crate::{files, root};
use base64::Engine as _;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub const DIM: usize = 768;
const MARK: &str = "<__media__>";
pub enum Media<'a> { Text(&'a str), File(&'a [u8]) }

pub struct Server { child: Child, port: u16, key: String, _job: Job }
struct Job(windows::Win32::Foundation::HANDLE);
unsafe impl Send for Job {}
impl Drop for Job { fn drop(&mut self) { unsafe { let _ = windows::Win32::Foundation::CloseHandle(self.0); } } }
/// The helper ends with us, even if we crash.
fn job_for(c: &Child) -> Result<Job, String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::*;
    unsafe {
        let j = Job(CreateJobObjectW(None, None).map_err(|e| e.to_string())?);
        let mut i = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(j.0, JobObjectExtendedLimitInformation, &i as *const _ as *const _, std::mem::size_of_val(&i) as u32).map_err(|e| e.to_string())?;
        AssignProcessToJobObject(j.0, HANDLE(c.as_raw_handle())).map_err(|e| e.to_string())?;
        Ok(j)
    }
}

impl Server {
    /// `media`: also load the picture/sound part (indexing). `gpu`: run on the graphics card when there is one.
    pub fn start(indexing: bool, gpu: bool, threads: usize) -> Result<Server, String> {
        use std::os::windows::process::CommandExt;
        let media = indexing && files::has_media();
        let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
        let mut k = [0u8; 16];
        getrandom::getrandom(&mut k).map_err(|e| e.to_string())?;
        let key: String = k.iter().map(|b| format!("{b:02x}")).collect();
        let t = threads.max(1).to_string();
        let mut c = Command::new(files::engine_exe());
        c.arg("-m").arg(files::text_model());
        if media { c.arg("--mmproj").arg(files::media_model()).args(["--image-min-tokens", "1", "--image-max-tokens", "280"]); }
        let ub = if indexing { "1024" } else { "512" };
        let slots = if indexing { 4 } else { 1 };
        c.args(["--embeddings", "--pooling", "mean", "-b", ub, "-ub", ub, "-np", &slots.to_string(), "-c", &(slots * ub.parse::<usize>().unwrap()).to_string(), "-t", &t, "-tb", &t]);
        c.args(["--host", "127.0.0.1", "--port", &port.to_string(), "--no-ui", "--offline", "-cram", "0", "--no-slots"]);
        if gpu { c.args(["-ngl", "all"]); } else { c.args(["-dev", "none", "-ngl", "0"]); if media { c.arg("--no-mmproj-offload"); } }
        c.env("LLAMA_MEDIA_MARKER", MARK).env("LLAMA_API_KEY", &key);
        let log = std::fs::File::create(root().join(if indexing { "engine-index.log" } else { "engine-search.log" })).map_err(|e| e.to_string())?;
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(log).current_dir(root().join("engine"));
        c.creation_flags(0x0800_0000 | if indexing { 0x4000 } else { 0 }); // no window; below-normal priority while indexing
        let mut child = c.spawn().map_err(|e| format!("The AI engine could not start: {e}"))?;
        let job = match job_for(&child) { Ok(j) => j, Err(e) => { let _ = child.kill(); return Err(e); } };
        let mut s = Server { child, port, key, _job: job };
        let t0 = Instant::now();
        loop {
            if let Ok(Some(st)) = s.child.try_wait() { return Err(format!("The AI engine stopped while starting ({st})")); }
            if matches!(s.http("GET", "/health", b""), Ok((200, _))) { return Ok(s); }
            if t0.elapsed() > Duration::from_secs(120) { return Err("The AI engine did not become ready".into()); }
            std::thread::sleep(Duration::from_millis(60));
        }
    }
    pub fn pid(&self) -> u32 { self.child.id() }
    pub fn alive(&mut self) -> bool { matches!(self.child.try_wait(), Ok(None)) }

    fn http(&self, method: &str, path: &str, body: &[u8]) -> Result<(u16, Vec<u8>), String> {
        let e = |e: std::io::Error| format!("engine: {e}");
        let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], self.port).into(), Duration::from_secs(5)).map_err(e)?;
        let _ = s.set_read_timeout(Some(Duration::from_secs(300)));
        let _ = s.set_nodelay(true);
        let head = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", self.key, body.len());
        s.write_all(head.as_bytes()).map_err(e)?;
        s.write_all(body).map_err(e)?;
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).map_err(e)?;
        let p = buf.windows(4).position(|w| w == b"\r\n\r\n").ok_or("engine: bad answer")?;
        let h = String::from_utf8_lossy(&buf[..p]).to_lowercase();
        let code = h.split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or("engine: bad answer")?;
        let mut b = buf[p + 4..].to_vec();
        if h.contains("transfer-encoding: chunked") { b = unchunk(&b); }
        Ok((code, b))
    }

    /// One normalized vector per input. An `Err` is about the whole request.
    pub fn embed(&self, items: &[Media]) -> Result<Vec<Vec<f32>>, String> {
        let input: Vec<Value> = items.iter().map(|m| match m {
            Media::Text(t) => json!(t),
            Media::File(b) => json!({"prompt_string": MARK, "multimodal_data": [base64::engine::general_purpose::STANDARD.encode(b)]}),
        }).collect();
        let (code, b) = self.http("POST", "/v1/embeddings", json!({"input": input, "encoding_format": "float"}).to_string().as_bytes())?;
        let v: Value = serde_json::from_slice(&b).map_err(|e| format!("engine: {e}"))?;
        if code != 200 { return Err(format!("model: {}", v["error"]["message"].as_str().unwrap_or("error"))); }
        let mut out = vec![Vec::new(); items.len()];
        for d in v["data"].as_array().ok_or("engine: no data")? {
            let i = d["index"].as_u64().unwrap_or(0) as usize;
            let x: Vec<f32> = d["embedding"].as_array().ok_or("engine: no vector")?.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
            if x.len() != DIM || i >= out.len() { return Err("engine: unexpected vector".into()); }
            out[i] = x;
        }
        if out.iter().any(|x| x.is_empty()) { return Err("engine: missing vector".into()); }
        Ok(out)
    }
    pub fn query(&self, text: &str) -> Result<Vec<f32>, String> {
        let t: String = text.chars().take(400).collect();
        self.embed(&[Media::Text(&format!("task: search result | query: {t}"))]).map(|mut v| v.remove(0))
    }
}
impl Drop for Server { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }

fn unchunk(mut b: &[u8]) -> Vec<u8> {
    let mut o = Vec::new();
    while let Some(p) = b.windows(2).position(|w| w == b"\r\n") {
        let n = usize::from_str_radix(std::str::from_utf8(&b[..p]).unwrap_or("0").split(';').next().unwrap_or("0").trim(), 16).unwrap_or(0);
        if n == 0 || p + 2 + n > b.len() { break; }
        o.extend_from_slice(&b[p + 2..p + 2 + n]);
        b = &b[(p + 4 + n).min(b.len())..];
    }
    o
}
pub fn dot(a: &[f32], b: &[f32]) -> f32 { a.iter().zip(b).map(|(x, y)| x * y).sum() }

/// Graphics card or processor for indexing: measured once on this PC. The card must also give the same vectors.
pub fn choose_device(threads: usize) -> (bool, Option<Server>) {
    let f = root().join("device.txt");
    if let Ok(s) = std::fs::read_to_string(&f) { return (s.starts_with("gpu"), None); }
    let (w, h) = (528usize, 528usize);
    let px: Vec<u8> = (0..w * h).flat_map(|i| { let (x, y) = (i % w, i / w); [(x * 255 / w) as u8, (y * 255 / h) as u8, if (x / 48 + y / 48) % 2 == 0 { 220 } else { 30 }] }).collect();
    let img = crate::read::bmp(&px, w, h);
    let words = "The quick brown fox jumps over the lazy dog near the river bank. ".repeat(14);
    let media = files::has_media();
    let item = || if media { Media::File(&img) } else { Media::Text(&words) };
    let time = |s: &Server| -> Option<(f64, Vec<f32>)> {
        s.embed(&[item()]).ok()?;
        let t = Instant::now();
        let v = s.embed(&[item()]).ok()?.remove(0);
        Some((t.elapsed().as_secs_f64(), v))
    };
    let g = Server::start(true, true, threads).ok();
    let gt = g.as_ref().and_then(|s| time(s));
    let Some((gs, gv)) = gt else { let _ = std::fs::write(&f, "cpu (graphics card not usable)"); return (false, None) };
    let c = Server::start(true, false, threads).ok();
    let ct = c.as_ref().and_then(|s| time(s));
    let (gpu, note) = match ct {
        Some((cs, cv)) => { let same = dot(&gv, &cv); (gs < cs * 0.8 && same > 0.98, format!("{gs:.2} s on the card, {cs:.2} s on the processor, agreement {same:.4}")) }
        None => (true, "processor run failed".into()),
    };
    let _ = std::fs::write(&f, format!("{} ({note})", if gpu { "gpu" } else { "cpu" }));
    if gpu { (true, g) } else { (false, c) }
}
