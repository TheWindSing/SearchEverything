//! Reading files with what Windows already has: WIC (pictures), Windows.Data.Pdf (PDF pages), Windows.Media.Ocr (text in
//! pictures and pages) and Media Foundation (sound and video frames). No extra libraries are shipped.
use crate::wide;
use std::io::Read;
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;

type R<T> = Result<T, String>;
fn es<E: std::fmt::Display>(e: E) -> String { e.to_string() }

pub fn init_com() { unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); } }

/// 24-bit BMP from packed RGB (what the model's reader takes without any loss).
pub fn bmp(rgb: &[u8], w: usize, h: usize) -> Vec<u8> {
    let stride = (w * 3 + 3) & !3;
    let size = 54 + stride * h;
    let mut o = Vec::with_capacity(size);
    o.extend_from_slice(b"BM");
    for v in [size as u32, 0, 54, 40, w as u32, h as u32] { o.extend_from_slice(&v.to_le_bytes()); }
    o.extend_from_slice(&[1, 0, 24, 0]);
    for v in [0u32, (stride * h) as u32, 2835, 2835, 0, 0] { o.extend_from_slice(&v.to_le_bytes()); }
    for y in (0..h).rev() {
        let row = &rgb[y * w * 3..(y + 1) * w * 3];
        for p in row.chunks_exact(3) { o.extend_from_slice(&[p[2], p[1], p[0]]); }
        o.resize(o.len() + stride - w * 3, 0);
    }
    o
}
/// The size the model expects: fills `budget` tokens of 48 x 48 px, keeping the shape (as in the reference and in DigUp).
pub fn target(w: usize, h: usize, budget: usize) -> Option<(usize, usize)> {
    if w == 0 || h == 0 { return None; }
    let k = ((budget * 9 * 256) as f64 / (w * h) as f64).sqrt();
    let (mut tw, mut th) = ((k * w as f64 / 48.0) as usize * 48, (k * h as f64 / 48.0) as usize * 48);
    if tw == 0 && th == 0 { return None; }
    if th == 0 { th = 48; tw = (w / h * 48).min(budget * 48); }
    if tw == 0 { tw = 48; th = (h / w * 48).min(budget * 48); }
    Some((tw, th))
}

/// A decoded picture that can be scaled as needed. Orientation from the camera is applied.
pub struct Picture { f: IWICImagingFactory, src: IWICBitmapSource, turn: WICBitmapTransformOptions, pub w: usize, pub h: usize }
fn factory() -> R<IWICImagingFactory> { unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(es) } }
impl Picture {
    pub fn open(path: &str) -> R<Picture> {
        unsafe {
            let f = factory()?;
            let d = f.CreateDecoderFromFilename(PCWSTR(wide(path).as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).map_err(es)?;
            let fr = d.GetFrame(0).map_err(es)?;
            let turn = orientation(&fr);
            Picture::from(f, fr.cast().map_err(es)?, turn)
        }
    }
    pub fn from_bgra(px: &[u8], w: usize, h: usize) -> R<Picture> {
        unsafe {
            let f = factory()?;
            let b = f.CreateBitmapFromMemory(w as u32, h as u32, &GUID_WICPixelFormat32bppBGR, (w * 4) as u32, px).map_err(es)?;
            Picture::from(f, b.cast().map_err(es)?, WICBitmapTransformRotate0)
        }
    }
    unsafe fn from(f: IWICImagingFactory, src: IWICBitmapSource, turn: WICBitmapTransformOptions) -> R<Picture> {
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h).map_err(es)?;
        if w == 0 || h == 0 || w as u64 * h as u64 > 400_000_000 { return Err("unusual picture size".into()); }
        let swap = turn.0 & 1 == 1;
        Ok(Picture { f, src, turn, w: if swap { h } else { w } as usize, h: if swap { w } else { h } as usize })
    }
    /// Pixels as BGRA on white, scaled to exactly w x h (after orientation).
    pub fn bgra(&self, w: usize, h: usize) -> R<Vec<u8>> {
        unsafe {
            let (sw, sh) = if self.turn.0 & 1 == 1 { (h, w) } else { (w, h) };
            let c = self.f.CreateFormatConverter().map_err(es)?;
            c.Initialize(&self.src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(es)?;
            let s = self.f.CreateBitmapScaler().map_err(es)?;
            s.Initialize(&c, sw as u32, sh as u32, WICBitmapInterpolationModeHighQualityCubic).map_err(es)?;
            // decode once into memory: turning a streamed picture would decode it many times
            let m = self.f.CreateBitmapFromSource(&s, WICBitmapCacheOnLoad).map_err(es)?;
            let t = self.f.CreateBitmapFlipRotator().map_err(es)?;
            t.Initialize(&m, self.turn).map_err(es)?;
            let mut px = vec![0u8; w * h * 4];
            t.CopyPixels(std::ptr::null(), (w * 4) as u32, &mut px).map_err(es)?;
            for p in px.chunks_exact_mut(4) { let a = 255 - p[3]; for c in &mut p[..3] { *c = c.saturating_add(a); } p[3] = 255; }
            Ok(px)
        }
    }
    /// Ready for the model.
    pub fn for_model(&self, budget: usize) -> R<Vec<u8>> {
        let (w, h) = target(self.w, self.h, budget).ok_or("picture too thin")?;
        let rgb: Vec<u8> = self.bgra(w, h)?.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
        Ok(bmp(&rgb, w, h))
    }
    /// Words in the picture (Windows' own text recognition, in the languages installed on this PC).
    pub fn text(&self) -> String { self.text_inner().unwrap_or_default() }
    fn text_inner(&self) -> R<String> {
        use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
        use windows::Media::Ocr::OcrEngine;
        use windows::Storage::Streams::DataWriter;
        let e = OcrEngine::TryCreateFromUserProfileLanguages().map_err(es)?;
        let max = OcrEngine::MaxImageDimension().unwrap_or(2600).min(2400) as f64;
        let k = (max / self.w.max(self.h) as f64).min(1.0);
        let (w, h) = (((self.w as f64 * k) as usize).max(40), ((self.h as f64 * k) as usize).max(40));
        let px = self.bgra(w, h)?;
        let d = DataWriter::new().map_err(es)?;
        d.WriteBytes(&px).map_err(es)?;
        let b = SoftwareBitmap::CreateCopyFromBuffer(&d.DetachBuffer().map_err(es)?, BitmapPixelFormat::Bgra8, w as i32, h as i32).map_err(es)?;
        let r = e.RecognizeAsync(&b).map_err(es)?.join().map_err(es)?;
        let mut out = String::new();
        for l in r.Lines().map_err(es)? { out.push_str(&l.Text().map_err(es)?.to_string_lossy()); out.push('\n'); }
        Ok(out)
    }
}
unsafe fn orientation(fr: &IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    let Ok(q) = fr.GetMetadataQueryReader() else { return WICBitmapTransformRotate0 };
    for p in ["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}"] {
        let mut v = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::default();
        if q.GetMetadataByName(PCWSTR(wide(p).as_ptr()), &mut v).is_ok() {
            if let Ok(o) = u16::try_from(&v) {
                return WICBitmapTransformOptions(match o { 2 => 8, 3 => 2, 4 => 16, 5 => 1 | 16, 6 => 1, 7 => 1 | 8, 8 => 3, _ => 0 });
            }
        }
    }
    WICBitmapTransformRotate0
}

/// PDF pages, drawn by Windows itself.
pub struct Pdf { d: windows::Data::Pdf::PdfDocument, pub pages: u32 }
impl Pdf {
    pub fn open(path: &str) -> R<Pdf> {
        let f = windows::Storage::StorageFile::GetFileFromPathAsync(&HSTRING::from(path)).map_err(es)?.join().map_err(es)?;
        let d = windows::Data::Pdf::PdfDocument::LoadFromFileAsync(&f).map_err(es)?.join().map_err(es)?;
        let pages = d.PageCount().map_err(es)?;
        Ok(Pdf { d, pages })
    }
    pub fn page(&self, i: u32) -> R<Picture> {
        use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
        let p = self.d.GetPage(i).map_err(es)?;
        let s = p.Size().map_err(es)?;
        let k = 1700.0 / s.Width.max(s.Height).max(1.0);
        let o = windows::Data::Pdf::PdfPageRenderOptions::new().map_err(es)?;
        o.SetDestinationWidth((s.Width * k).max(16.0) as u32).map_err(es)?;
        o.SetDestinationHeight((s.Height * k).max(16.0) as u32).map_err(es)?;
        let st = InMemoryRandomAccessStream::new().map_err(es)?;
        p.RenderWithOptionsToStreamAsync(&st, &o).map_err(es)?.join().map_err(es)?;
        let n = st.Size().map_err(es)? as u32;
        let rd = DataReader::CreateDataReader(&st.GetInputStreamAt(0).map_err(es)?).map_err(es)?;
        rd.LoadAsync(n).map_err(es)?.join().map_err(es)?;
        let mut b = vec![0u8; n as usize];
        rd.ReadBytes(&mut b).map_err(es)?;
        let _ = p.Close();
        unsafe {
            let f = factory()?;
            let ws = f.CreateStream().map_err(es)?;
            ws.InitializeFromMemory(&b).map_err(es)?;
            let dec = f.CreateDecoderFromStream(&ws, std::ptr::null(), WICDecodeMetadataCacheOnDemand).map_err(es)?;
            let fr = dec.GetFrame(0).map_err(es)?;
            // copy out: the stream borrows `b`
            let m = f.CreateBitmapFromSource(&fr, WICBitmapCacheOnLoad).map_err(es)?;
            Picture::from(f, m.cast().map_err(es)?, WICBitmapTransformRotate0)
        }
    }
}

// ------------------------------------------------------------------ text documents
fn entities(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&nbsp;", " ").replace("&amp;", "&")
}
/// Tags out, paragraph and cell ends become breaks.
fn xml_text(s: &str) -> String {
    let mut o = String::with_capacity(s.len() / 3);
    let mut rest = s;
    while let Some(a) = rest.find('<') {
        o.push_str(&rest[..a]);
        let Some(b) = rest[a..].find('>') else { rest = ""; break };
        let tag = &rest[a + 1..a + b];
        let name = tag.trim_start_matches('/').split([' ', '/', '\r', '\n', '\t']).next().unwrap_or("").to_ascii_lowercase();
        rest = &rest[a + b + 1..];
        if (name == "script" || name == "style" || name == "head") && !tag.starts_with('/') && !tag.ends_with('/') {
            let end = format!("</{name}");
            let low = rest.to_ascii_lowercase();
            rest = low.find(&end).map(|p| &rest[p..]).unwrap_or("");
        }
        match name.as_str() {
            "w:p" | "a:p" | "p" | "br" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "text:p" | "text:h" | "si" | "w:br" | "row" if tag.starts_with('/') || tag.ends_with('/') || name == "br" => o.push('\n'),
            "w:tab" | "td" | "th" | "c" | "table:table-cell" => o.push(' '),
            _ => {}
        }
    }
    o.push_str(rest);
    entities(&o)
}
fn read_text(path: &str, max: u64) -> R<String> {
    let mut b = Vec::new();
    std::fs::File::open(path).map_err(es)?.take(max).read_to_end(&mut b).map_err(es)?;
    if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) {
        let le = b[0] == 0xFF;
        let u: Vec<u16> = b[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        return Ok(String::from_utf16_lossy(&u));
    }
    if b.iter().take(4096).any(|x| *x == 0) { return Err("not a text file".into()); }
    let s = b.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&b);
    Ok(match std::str::from_utf8(s) {
        Ok(t) => t.to_string(),
        Err(e) if e.error_len().is_none() => String::from_utf8_lossy(s).into_owned(), // cut inside a character
        Err(_) => s.iter().map(|c| *c as char).collect(),
    })
}
fn rtf(s: &str) -> String {
    let mut o = String::new();
    let (mut depth, mut skip) = (0i32, i32::MAX);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '{' => depth += 1,
            '}' => { depth -= 1; if depth < skip { skip = i32::MAX; } }
            '\\' => {
                let Some(&n) = it.peek() else { break };
                if n == '\'' {
                    it.next();
                    let h: String = it.by_ref().take(2).collect();
                    if depth < skip { if let Ok(b) = u8::from_str_radix(&h, 16) { o.push(b as char); } }
                } else if n.is_ascii_alphabetic() {
                    let mut w = String::new();
                    while let Some(&x) = it.peek() { if x.is_ascii_alphabetic() { w.push(x); it.next(); } else { break } }
                    let mut num = String::new();
                    while let Some(&x) = it.peek() { if x.is_ascii_digit() || (x == '-' && num.is_empty()) { num.push(x); it.next(); } else { break } }
                    if it.peek() == Some(&' ') { it.next(); }
                    match w.as_str() {
                        "par" | "line" | "row" => o.push('\n'),
                        "tab" | "cell" => o.push(' '),
                        "u" => { if depth < skip { if let Ok(v) = num.parse::<i32>() { if let Some(ch) = char::from_u32(if v < 0 { v + 65536 } else { v } as u32) { o.push(ch); } } } it.next(); }
                        "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "themedata" | "listtable" | "datastore" => skip = skip.min(depth),
                        _ => {}
                    }
                } else { it.next(); if n == '*' { skip = skip.min(depth); } else if depth < skip && matches!(n, '{' | '}' | '\\') { o.push(n); } }
            }
            '\r' | '\n' => {}
            _ => if depth < skip { o.push(c); }
        }
    }
    o
}
/// (place, text): the place is a slide or sheet number, 0 when there is none.
pub fn document(path: &str, ext: &str) -> R<Vec<(u32, String)>> {
    match ext {
        "docx" | "pptx" | "xlsx" | "odt" | "ods" | "odp" => {
            let mut z = zip::ZipArchive::new(std::fs::File::open(path).map_err(es)?).map_err(es)?;
            let mut names: Vec<String> = z.file_names().map(String::from).collect();
            let num = |n: &str| n.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse::<u32>().unwrap_or(0);
            names.retain(|n| match ext {
                "docx" => n == "word/document.xml" || n == "word/footnotes.xml",
                "pptx" => (n.starts_with("ppt/slides/slide") || n.starts_with("ppt/notesSlides/notesSlide")) && n.ends_with(".xml"),
                "xlsx" => n == "xl/sharedStrings.xml" || (n.starts_with("xl/worksheets/sheet") && n.ends_with(".xml")),
                _ => n == "content.xml",
            });
            names.sort_by_key(|n| (num(n), n.contains("notes")));
            let mut out = Vec::new();
            for n in names.iter().take(2000) {
                let mut b = Vec::new();
                z.by_name(n).map_err(es)?.take(40_000_000).read_to_end(&mut b).map_err(es)?;
                let mut x = String::from_utf8_lossy(&b).into_owned();
                // some programs keep the words of a spreadsheet inside the sheet
                if n.starts_with("xl/worksheets") { x = x.split("<is>").skip(1).map(|p| format!("{}<br/>", p.split("</is>").next().unwrap_or(""))).collect(); }
                if !x.is_empty() { out.push((if ext == "pptx" { num(n) } else { 0 }, xml_text(&x))); }
            }
            Ok(out)
        }
        "html" | "htm" => Ok(vec![(0, xml_text(&read_text(path, 8_000_000)?))]),
        "rtf" => Ok(vec![(0, rtf(&read_text(path, 20_000_000)?))]),
        _ => Ok(vec![(0, read_text(path, 8_000_000)?)]),
    }
}
/// Pieces of about `size` characters that overlap a little and break at spaces.
pub fn chunks(t: &str, size: usize, overlap: usize, limit: usize) -> Vec<String> {
    let mut clean = String::with_capacity(t.len());
    let mut nl = 0;
    let mut sp = false;
    for c in t.chars() {
        if c == '\n' { nl += 1; sp = false; if nl <= 2 { clean.push('\n'); } }
        else if c.is_whitespace() || c.is_control() { if !sp && nl == 0 { clean.push(' '); } sp = true; }
        else { clean.push(c); nl = 0; sp = false; }
    }
    let c: Vec<char> = clean.trim().chars().collect();
    let (mut a, mut out) = (0, Vec::new());
    while a < c.len() && out.len() < limit {
        let mut b = (a + size).min(c.len());
        if b < c.len() { if let Some(p) = (a + size / 2..b).rev().find(|i| c[*i].is_whitespace()) { b = p; } }
        let s: String = c[a..b].iter().collect();
        if !s.trim().is_empty() { out.push(s.trim().to_string()); }
        if b >= c.len() { break; }
        let mut n = b.saturating_sub(overlap).max(a + 1);
        while n < b && !c[n].is_whitespace() { n += 1; }
        a = n;
    }
    out
}
/// Has enough words for its meaning to be worth a vector (number dumps are kept for exact matching only).
pub fn wordy(s: &str) -> bool {
    let (mut l, mut n) = (0usize, 0usize);
    for c in s.chars() { if c.is_alphabetic() { l += 1; } if !c.is_whitespace() { n += 1; } }
    l >= 12 && l * 10 >= n * 4
}

// ------------------------------------------------------------------ sound and video
pub mod media {
    use super::*;
    use windows::Win32::Media::MediaFoundation::*;
    const VIDEO: u32 = 0xFFFF_FFFC;
    const AUDIO: u32 = 0xFFFF_FFFD;
    const ALL: u32 = 0xFFFF_FFFE;
    const SOURCE: u32 = 0xFFFF_FFFF;
    fn start() { static O: std::sync::Once = std::sync::Once::new(); O.call_once(|| unsafe { let _ = MFStartup(MF_VERSION, 0); }); }
    unsafe fn reader(path: &str, video: bool) -> R<IMFSourceReader> {
        start();
        let mut a = None;
        MFCreateAttributes(&mut a, 1).map_err(es)?;
        let a = a.ok_or("no attributes")?;
        if video { a.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(es)?; }
        let r = MFCreateSourceReaderFromURL(PCWSTR(wide(path).as_ptr()), &a).map_err(es)?;
        r.SetStreamSelection(ALL, false).map_err(es)?;
        r.SetStreamSelection(if video { VIDEO } else { AUDIO }, true).map_err(es)?;
        let t = MFCreateMediaType().map_err(es)?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, if video { &MFMediaType_Video } else { &MFMediaType_Audio }).map_err(es)?;
        t.SetGUID(&MF_MT_SUBTYPE, if video { &MFVideoFormat_RGB32 } else { &MFAudioFormat_Float }).map_err(es)?;
        r.SetCurrentMediaType(if video { VIDEO } else { AUDIO }, None, &t).map_err(es)?;
        Ok(r)
    }
    /// The next sample as (seconds, bytes); None at the end.
    unsafe fn next(r: &IMFSourceReader, s: u32) -> R<Option<(f64, Vec<u8>)>> {
        for _ in 0..400 {
            let (mut fl, mut ts, mut sm) = (0u32, 0i64, None);
            r.ReadSample(s, 0, None, Some(&mut fl), Some(&mut ts), Some(&mut sm)).map_err(es)?;
            if let Some(x) = sm {
                let b = x.ConvertToContiguousBuffer().map_err(es)?;
                let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
                b.Lock(&mut p, None, Some(&mut n)).map_err(es)?;
                let v = std::slice::from_raw_parts(p, n as usize).to_vec();
                let _ = b.Unlock();
                return Ok(Some((ts as f64 / 1e7, v)));
            }
            if fl & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 { return Ok(None); }
        }
        Ok(None)
    }
    fn wav(s: &[f32]) -> Vec<u8> {
        let n = s.len() as u32 * 2;
        let mut o = Vec::with_capacity(44 + n as usize);
        o.extend_from_slice(b"RIFF"); o.extend_from_slice(&(36 + n).to_le_bytes()); o.extend_from_slice(b"WAVEfmt ");
        o.extend_from_slice(&16u32.to_le_bytes()); o.extend_from_slice(&[1, 0, 1, 0]);
        o.extend_from_slice(&16000u32.to_le_bytes()); o.extend_from_slice(&32000u32.to_le_bytes()); o.extend_from_slice(&[2, 0, 16, 0]);
        o.extend_from_slice(b"data"); o.extend_from_slice(&n.to_le_bytes());
        for x in s { o.extend_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()); }
        o
    }
    /// Calls `f(start second, 16 kHz WAV)` for overlapping 30-second windows (every 25 s), up to `max` of them; f returns false to stop.
    pub fn sound(path: &str, max: usize, f: &mut dyn FnMut(f64, Vec<u8>) -> R<bool>) -> R<usize> {
        const RATE: usize = 16000;
        unsafe {
            let r = reader(path, false)?;
            let t = r.GetCurrentMediaType(AUDIO).map_err(es)?;
            let ch = t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).map_err(es)?.max(1) as usize;
            let rate = t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).map_err(es)?.max(1) as f64;
            let step = rate / RATE as f64;
            let mut win: Vec<f32> = Vec::with_capacity(30 * RATE);
            let (mut pos, mut edge, mut acc, mut cnt) = (0f64, step, 0f32, 0f32);
            let (mut n, mut first, mut fresh) = (0usize, 0f64, 0usize);
            let loud = |w: &[f32]| w.iter().map(|x| x * x).sum::<f32>() / w.len().max(1) as f32 > 1e-7;
            while let Some((_, b)) = next(&r, AUDIO)? {
                for fr in b.chunks_exact(4 * ch) {
                    acc += fr.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).sum::<f32>() / ch as f32;
                    cnt += 1.0;
                    pos += 1.0;
                    while pos >= edge {
                        win.push(if cnt > 0.0 { acc / cnt } else { win.last().copied().unwrap_or(0.0) });
                        fresh += 1;
                        edge += step;
                        acc = 0.0;
                        cnt = 0.0;
                    }
                    if win.len() >= 30 * RATE {
                        if loud(&win) { if !f(first, wav(&win[..30 * RATE]))? { return Ok(n); } n += 1; }
                        win.drain(..25 * RATE);
                        first += 25.0;
                        fresh = 0;
                        if n >= max { return Ok(n); }
                    }
                }
            }
            if fresh > RATE / 2 && loud(&win) { f(first, wav(&win))?; n += 1; }
            Ok(n)
        }
    }
    /// Calls `f(second, picture)` for up to `max` frames spread over the video; look-alikes are left out.
    pub fn frames(path: &str, max: usize, f: &mut dyn FnMut(f64, Picture) -> R<bool>) -> R<usize> {
        unsafe {
            let r = reader(path, true)?;
            let dur = r.GetPresentationAttribute(SOURCE, &MF_PD_DURATION).ok().and_then(|v| u64::try_from(&v).ok()).unwrap_or(0) as f64 / 1e7;
            let gap = (dur / max as f64).clamp(4.0, 120.0);
            let mut last: Option<(f64, Vec<u8>)> = None;
            let (mut n, mut at) = (0, (dur * 0.02).min(1.0));
            while n < max && (at < dur || n == 0) {
                let mut pv = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::from((at * 1e7) as i64);
                if r.SetCurrentPosition(&windows::core::GUID::zeroed(), &mut pv).is_err() && n > 0 { break; }
                let Some((ts, b)) = next(&r, VIDEO)? else { break };
                at += gap;
                let t = r.GetCurrentMediaType(VIDEO).map_err(es)?;
                let sz = t.GetUINT64(&MF_MT_FRAME_SIZE).map_err(es)?;
                let (w, h) = ((sz >> 32) as usize, (sz & 0xFFFF_FFFF) as usize);
                let st = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|x| x as i32).unwrap_or(w as i32 * 4);
                if b.len() < w * h * 4 { return Err("unexpected frame".into()); }
                let mut px = Vec::with_capacity(w * h * 4);
                let row = b.len() / h;
                for y in 0..h { let y = if st < 0 { h - 1 - y } else { y }; px.extend_from_slice(&b[y * row..y * row + w * 4]); }
                let p = Picture::from_bgra(&px, w, h)?;
                let small = p.bgra(16, 16)?;
                if let Some((lt, l)) = &last {
                    let d: u32 = l.iter().zip(&small).map(|(a, b)| a.abs_diff(*b) as u32).sum::<u32>() / l.len() as u32;
                    if *lt == ts || d < 6 { continue; }
                }
                last = Some((ts, small));
                if !f(ts, p)? { break; }
                n += 1;
            }
            Ok(n)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sizes_match_the_reference() {
        for (w, h, b) in [(4000, 3000, 140), (1080, 1920, 280), (640, 480, 70)] {
            let (tw, th) = target(w, h, b).unwrap();
            assert!(tw % 48 == 0 && th % 48 == 0 && tw * th <= b * 48 * 48, "{tw}x{th}");
        }
        assert_eq!(target(4000, 3000, 140), Some((624, 480)));
    }
    #[test]
    fn text_helpers() {
        assert_eq!(xml_text("<w:p><w:t>Pets &amp; dogs</w:t></w:p><script>x<y</script>ok"), "Pets & dogs\nok");
        let c = chunks(&"word ".repeat(1000), 1200, 150, 99);
        assert!(c.len() >= 4 && c.iter().all(|x| x.chars().count() <= 1200));
        assert!(wordy("The clause about pets in the lease") && !wordy("12 33.4 55 1 9 44 2, 1 a"));
        assert!(rtf("{\\rtf1{\\fonttbl{\\f0 Arial;}}Hello\\par World}").contains("Hello\nWorld"));
    }
}
