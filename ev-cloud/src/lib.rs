//! Cloud connectors (metadata only): Google Drive, OneDrive/SharePoint (Microsoft Graph) and Dropbox.
//! Sign-in is OAuth2 authorization-code + PKCE on a loopback port. The refresh token is stored encrypted with
//! Windows DPAPI, or on macOS in the login Keychain. You register the OAuth apps and put the client ids in
//! %APPDATA%\EverythingRust\cloud.json
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use ev_index::{parse_rfc3339, Index, DIR, ONLINE};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

pub struct Rec { pub id: String, pub parent: Option<String>, pub name: String, pub size: u64, pub mtime: i64, pub dir: bool, pub url: String }

pub const PROVIDERS: [(&str, &str, u8); 3] = [("google", "Google Drive", 1), ("onedrive", "OneDrive", 2), ("dropbox", "Dropbox", 3)];

pub fn data_dir() -> PathBuf {
    // EV_DATA_DIR: use another data folder (testing)
    if let Some(d) = std::env::var_os("EV_DATA_DIR") { let d = PathBuf::from(d); std::fs::create_dir_all(&d).ok(); return d; }
    #[cfg(windows)]
    let d = PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into())).join("EverythingRust");
    #[cfg(not(windows))]
    let d = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join("Library/Application Support/EverythingRust");
    std::fs::create_dir_all(&d).ok();
    d
}

// ------------------------------------------------------------------ generic tree -> index
pub fn ingest(ix: &mut Index, label: &str, source: u8, recs: Vec<Rec>) {
    let root = ix.push(label, u32::MAX, 0, 0, DIR | ONLINE, source);
    let mut ids: HashMap<String, u32> = HashMap::with_capacity(recs.len());
    let mut pending: Vec<(u32, Option<String>)> = Vec::with_capacity(recs.len());
    for r in &recs {
        let id = ix.push(&r.name, root, r.size, r.mtime, ONLINE | if r.dir { DIR } else { 0 }, source);
        ids.insert(r.id.clone(), id);
        if !r.url.is_empty() { ix.links.insert(id, r.url.clone()); }
        pending.push((id, r.parent.clone()));
    }
    for (id, p) in pending {
        if let Some(pid) = p.and_then(|p| ids.get(&p).copied()) { ix.entries[id as usize].parent = pid; }
    }
}

// ------------------------------------------------------------------ page parsers (unit-tested)
pub fn parse_google(v: &Value) -> (Vec<Rec>, Option<String>) {
    let mut out = Vec::new();
    for f in v["files"].as_array().into_iter().flatten() {
        out.push(Rec {
            id: f["id"].as_str().unwrap_or("").into(),
            parent: f["parents"][0].as_str().map(String::from),
            name: f["name"].as_str().unwrap_or("?").into(),
            size: f["size"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0),
            mtime: f["modifiedTime"].as_str().map(parse_rfc3339).unwrap_or(0),
            dir: f["mimeType"].as_str() == Some("application/vnd.google-apps.folder"),
            url: f["webViewLink"].as_str().unwrap_or("").into(),
        });
    }
    (out, v["nextPageToken"].as_str().map(String::from))
}

pub fn parse_graph(v: &Value) -> (Vec<Rec>, Option<String>) {
    let mut out = Vec::new();
    for f in v["value"].as_array().into_iter().flatten() {
        if f.get("deleted").is_some() || f.get("root").is_some() { continue; }
        out.push(Rec {
            id: f["id"].as_str().unwrap_or("").into(),
            parent: f["parentReference"]["id"].as_str().map(String::from),
            name: f["name"].as_str().unwrap_or("?").into(),
            size: f["size"].as_u64().unwrap_or(0),
            mtime: f["lastModifiedDateTime"].as_str().map(parse_rfc3339).unwrap_or(0),
            dir: f.get("folder").is_some(),
            url: f["webUrl"].as_str().unwrap_or("").into(),
        });
    }
    (out, v["@odata.nextLink"].as_str().map(String::from))
}

pub fn parse_dropbox(v: &Value) -> Vec<Rec> {
    let mut out = Vec::new();
    for f in v["entries"].as_array().into_iter().flatten() {
        let low = f["path_lower"].as_str().unwrap_or("").to_string();
        let disp = f["path_display"].as_str().unwrap_or("");
        let parent = low.rsplit_once('/').map(|x| x.0.to_string()).filter(|p| !p.is_empty());
        out.push(Rec {
            id: low, parent, name: f["name"].as_str().unwrap_or("?").into(),
            size: f["size"].as_u64().unwrap_or(0),
            mtime: f["server_modified"].as_str().map(parse_rfc3339).unwrap_or(0),
            dir: f[".tag"].as_str() == Some("folder"),
            url: format!("https://www.dropbox.com/home{}", disp.replace(' ', "%20")),
        });
    }
    out
}

// ------------------------------------------------------------------ config + tokens
fn config() -> Value {
    std::fs::read_to_string(data_dir().join("cloud.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}))
}
pub fn write_config_template() {
    let p = data_dir().join("cloud.json");
    if !p.exists() {
        let t = json!({
            "google":   {"client_id": "", "client_secret": ""},
            "onedrive": {"client_id": ""},
            "dropbox":  {"client_id": "", "port": 53682}
        });
        std::fs::write(p, serde_json::to_string_pretty(&t).unwrap()).ok();
    }
}
#[cfg(windows)]
fn tokens_path() -> PathBuf { data_dir().join("tokens.bin") }

#[cfg(windows)]
fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::*;
    unsafe {
        let inb = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if protect { CryptProtectData(&inb, None, None, None, None, 0, &mut out).ok()?; }
        else { CryptUnprotectData(&inb, None, None, None, None, 0, &mut out).ok()?; }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
        Some(v)
    }
}
#[cfg(windows)]
fn load_tokens() -> Value {
    std::fs::read(tokens_path()).ok().and_then(|b| dpapi(&b, false)).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(json!({}))
}
#[cfg(windows)]
fn store_tokens(t: &Value) {
    if let Some(b) = dpapi(serde_json::to_string(t).unwrap().as_bytes(), true) { std::fs::write(tokens_path(), b).ok(); }
}
/// macOS: the refresh tokens live in the login Keychain (generic password, service "com.saleque.everythingrust").
#[cfg(target_os = "macos")]
const KC_SERVICE: &str = "com.saleque.everythingrust";
#[cfg(target_os = "macos")]
fn load_tokens() -> Value {
    use security_framework::passwords::get_generic_password;
    let mut t = json!({});
    for (key, _, _) in PROVIDERS {
        if let Ok(b) = get_generic_password(KC_SERVICE, key) {
            if let Ok(s) = String::from_utf8(b) { t[key] = json!(s); }
        }
    }
    t
}
#[cfg(target_os = "macos")]
fn store_tokens(t: &Value) {
    use security_framework::passwords::{delete_generic_password, set_generic_password};
    for (key, _, _) in PROVIDERS {
        match t[key].as_str() {
            Some(v) => { let _ = set_generic_password(KC_SERVICE, key, v.as_bytes()); }
            None => { let _ = delete_generic_password(KC_SERVICE, key); }
        }
    }
}
fn save_token(provider: &str, refresh: &str) {
    let mut t = load_tokens();
    t[provider] = json!(refresh);
    store_tokens(&t);
}
pub fn get_client(provider: &str) -> (String, String) {
    let c = config(); (c[provider]["client_id"].as_str().unwrap_or("").into(), c[provider]["client_secret"].as_str().unwrap_or("").into())
}
pub fn set_client(provider: &str, id: &str, secret: &str) {
    write_config_template();
    let mut c = config();
    if !c.is_object() { c = json!({}); }
    c[provider]["client_id"] = json!(id.trim());
    if provider == "google" { c[provider]["client_secret"] = json!(secret.trim()); }
    if provider == "dropbox" && c[provider]["port"].is_null() { c[provider]["port"] = json!(53682); }
    std::fs::write(data_dir().join("cloud.json"), serde_json::to_string_pretty(&c).unwrap()).ok();
}
pub fn sign_out(provider: &str) {
    let mut t = load_tokens();
    if let Some(o) = t.as_object_mut() { o.remove(provider); }
    store_tokens(&t);
}
pub fn signed_in(provider: &str) -> bool { load_tokens()[provider].as_str().is_some() }
pub fn configured(provider: &str) -> bool { config()[provider]["client_id"].as_str().map(|s| !s.is_empty()).unwrap_or(false) }

// ------------------------------------------------------------------ OAuth (PKCE, loopback)
struct Oauth { auth: &'static str, token: &'static str, scope: &'static str, extra: &'static [(&'static str, &'static str)], host: &'static str }
fn oauth(provider: &str) -> Option<Oauth> {
    Some(match provider {
        "google" => Oauth { auth: "https://accounts.google.com/o/oauth2/v2/auth", token: "https://oauth2.googleapis.com/token",
            scope: "https://www.googleapis.com/auth/drive.metadata.readonly", extra: &[("access_type", "offline"), ("prompt", "consent")], host: "127.0.0.1" },
        "onedrive" => Oauth { auth: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize", token: "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            scope: "Files.Read.All offline_access", extra: &[], host: "localhost" },
        "dropbox" => Oauth { auth: "https://www.dropbox.com/oauth2/authorize", token: "https://api.dropboxapi.com/oauth2/token",
            scope: "files.metadata.read", extra: &[("token_access_type", "offline")], host: "localhost" },
        _ => return None,
    })
}

fn rand_b64(n: usize) -> String { let mut b = vec![0u8; n]; getrandom::getrandom(&mut b).ok(); B64.encode(b) }
fn pct_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
fn pct_decode(s: &str) -> String {
    let b = s.as_bytes(); let mut o = Vec::new(); let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() + 0 && i + 2 <= b.len() - 1 { if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) { o.push(v); i += 3; continue; } }
        o.push(if b[i] == b'+' { b' ' } else { b[i] }); i += 1;
    }
    String::from_utf8_lossy(&o).into_owned()
}
pub mod http;

/// Open `url` in the default browser.
pub fn open_in_browser(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Opens the browser for sign-in and stores the refresh token. Blocks until done (run it from a thread or terminal).
pub fn login(provider: &str) -> Result<(), String> {
    let o = oauth(provider).ok_or("unknown provider")?;
    let cfg = config(); let c = &cfg[provider];
    let client_id = c["client_id"].as_str().filter(|s| !s.is_empty()).ok_or_else(|| format!("add the {provider} client_id to {}", data_dir().join("cloud.json").display()))?;
    let port = c["port"].as_u64().unwrap_or(0) as u16;
    let l = TcpListener::bind(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    let port = l.local_addr().unwrap().port();
    let redirect = format!("http://{}:{}", o.host, port);
    let verifier = rand_b64(48);
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    let state = rand_b64(16);
    let mut url = format!("{}?response_type=code&client_id={}&redirect_uri={}&scope={}&code_challenge={}&code_challenge_method=S256&state={}",
        o.auth, pct_encode(client_id), pct_encode(&redirect), pct_encode(o.scope), challenge, state);
    for (k, v) in o.extra { url += &format!("&{k}={v}"); }
    open_in_browser(&url);
    let (mut s, _) = l.accept().map_err(|e| e.to_string())?;
    let mut buf = [0u8; 4096]; let n = s.read(&mut buf).map_err(|e| e.to_string())?;
    let req = String::from_utf8_lossy(&buf[..n]).to_string();
    let q = req.lines().next().and_then(|l| l.split(' ').nth(1)).and_then(|p| p.split_once('?')).map(|x| x.1.to_string()).unwrap_or_default();
    let params: HashMap<String, String> = q.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_string(), pct_decode(v))).collect();
    let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<html><body style='font-family:-apple-system, Segoe UI;padding:40px'><h2>Signed in</h2>You can close this tab and return to Search Everything.</body></html>");
    if params.get("state").map(|x| x.as_str()) != Some(state.as_str()) { return Err("sign-in state mismatch".into()); }
    let code = params.get("code").ok_or_else(|| format!("sign-in refused: {}", params.get("error").cloned().unwrap_or_default()))?;
    let mut form = vec![("grant_type", "authorization_code"), ("code", code.as_str()), ("redirect_uri", redirect.as_str()), ("client_id", client_id), ("code_verifier", verifier.as_str())];
    let secret = c["client_secret"].as_str().unwrap_or("").to_string();
    if !secret.is_empty() { form.push(("client_secret", secret.as_str())); }
    let r: Value = http::post_form(o.token, &form)?;
    let rt = r["refresh_token"].as_str().ok_or("no refresh token returned")?;
    save_token(provider, rt);
    Ok(())
}

fn access_token(provider: &str) -> Result<String, String> {
    let o = oauth(provider).ok_or("unknown provider")?;
    let cfg = config(); let c = &cfg[provider];
    let client_id = c["client_id"].as_str().unwrap_or("");
    let rt = load_tokens()[provider].as_str().map(String::from).ok_or("not signed in")?;
    let mut form = vec![("grant_type", "refresh_token"), ("refresh_token", rt.as_str()), ("client_id", client_id)];
    let secret = c["client_secret"].as_str().unwrap_or("").to_string();
    if !secret.is_empty() { form.push(("client_secret", secret.as_str())); }
    let r: Value = http::post_form(o.token, &form)?;
    if let Some(n) = r["refresh_token"].as_str() { save_token(provider, n); }
    r["access_token"].as_str().map(String::from).ok_or_else(|| "no access token".into())
}

// ------------------------------------------------------------------ sync
/// Fetch the whole metadata tree of one provider into a fresh Index.
pub fn sync(provider: &str) -> Result<Index, String> {
    let (_, label, source) = *PROVIDERS.iter().find(|p| p.0 == provider).ok_or("unknown provider")?;
    let tok = access_token(provider)?;
    let bearer = format!("Bearer {tok}");
    let mut recs: Vec<Rec> = Vec::new();
    match provider {
        "google" => {
            let mut page: Option<String> = None;
            loop {
                let mut q: Vec<(&str, &str)> = vec![("pageSize", "1000"), ("corpora", "user"), ("includeItemsFromAllDrives", "true"), ("supportsAllDrives", "true"),
                    ("q", "trashed=false"), ("fields", "nextPageToken,files(id,name,parents,size,modifiedTime,mimeType,webViewLink)")];
                if let Some(p) = &page { q.push(("pageToken", p.as_str())); }
                let v: Value = http::get_json("https://www.googleapis.com/drive/v3/files", &q, Some(&bearer))?;
                let (mut r, next) = parse_google(&v);
                recs.append(&mut r);
                match next { Some(n) => page = Some(n), None => break }
            }
        }
        "onedrive" => {
            let mut url = "https://graph.microsoft.com/v1.0/me/drive/root/delta?$select=id,name,size,lastModifiedDateTime,parentReference,folder,webUrl,deleted,root&$top=1000".to_string();
            loop {
                let v: Value = http::get_json(&url, &[], Some(&bearer))?;
                let (mut r, next) = parse_graph(&v);
                recs.append(&mut r);
                match next { Some(n) => url = n, None => break }
            }
        }
        "dropbox" => {
            let mut v: Value = http::post_json("https://api.dropboxapi.com/2/files/list_folder", &bearer, &json!({"path": "", "recursive": true, "limit": 2000}))?;
            loop {
                recs.append(&mut parse_dropbox(&v));
                if v["has_more"].as_bool() != Some(true) { break; }
                let cur = v["cursor"].as_str().unwrap_or("").to_string();
                v = http::post_json("https://api.dropboxapi.com/2/files/list_folder/continue", &bearer, &json!({"cursor": cur}))?;
            }
        }
        _ => return Err("unknown provider".into()),
    }
    let mut ix = Index::default();
    ingest(&mut ix, label, source, recs);
    Ok(ix)
}

/// Merge several indexes into one (for the cloud file).
pub fn merge(parts: Vec<Index>) -> Index {
    let mut out = Index::default();
    for p in parts {
        let base = out.entries.len() as u32;
        for e in p.entries.iter() {
            let id = out.push(p.name(e), if e.parent == u32::MAX { u32::MAX } else { e.parent + base }, e.size(), e.mtime(), e.flags, e.source);
            if let Some(u) = p.links.get(&(id - base)) { out.links.insert(id, u.clone()); }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: char = ev_index::SEP;
    #[test]
    fn google_page_to_tree() {
        let v = json!({"nextPageToken":"t2","files":[
            {"id":"f1","name":"Papers","mimeType":"application/vnd.google-apps.folder","parents":["root0"]},
            {"id":"a1","name":"thesis.pdf","size":"2048","parents":["f1"],"modifiedTime":"2024-05-17T09:30:12.000Z","webViewLink":"https://drive.google.com/file/d/a1/view"}]});
        let (recs, next) = parse_google(&v);
        assert_eq!(next.as_deref(), Some("t2"));
        let mut ix = Index::default();
        ingest(&mut ix, "Google Drive", 1, recs);
        let hit = ix.search("thesis ext:pdf", 5);
        assert_eq!(hit.len(), 1);
        assert_eq!(ix.path(hit[0]), format!("Google Drive{S}Papers{S}thesis.pdf"));
        assert!(ix.links.get(&hit[0]).unwrap().contains("drive.google.com"));
    }
    #[test]
    fn graph_and_dropbox_pages() {
        let g = json!({"@odata.nextLink":"n","value":[{"id":"r","name":"root","root":{}},{"id":"d","name":"Docs","folder":{},"parentReference":{"id":"r"}},{"id":"x","name":"a.docx","size":5,"parentReference":{"id":"d"},"webUrl":"https://onedrive/x"}]});
        let (recs, next) = parse_graph(&g);
        assert_eq!(recs.len(), 2); assert!(next.is_some());
        let mut ix = Index::default(); ingest(&mut ix, "OneDrive", 2, recs);
        assert_eq!(ix.path(ix.search("a.docx", 1)[0]), format!("OneDrive{S}Docs{S}a.docx"));
        let d = json!({"entries":[{".tag":"folder","name":"Lab","path_lower":"/lab","path_display":"/Lab"},{".tag":"file","name":"data.csv","path_lower":"/lab/data.csv","path_display":"/Lab/data.csv","size":9}]});
        let mut ix = Index::default(); ingest(&mut ix, "Dropbox", 3, parse_dropbox(&d));
        assert_eq!(ix.path(ix.search("data.csv", 1)[0]), format!("Dropbox{S}Lab{S}data.csv"));
    }
    #[test]
    fn pkce_helpers() {
        assert_eq!(pct_decode("a%20b%2Fc+d"), "a b/c d");
        assert_eq!(pct_encode("a b/c"), "a%20b%2Fc");
        #[cfg(windows)]
        { let t = dpapi(b"secret", true).unwrap(); assert_eq!(dpapi(&t, false).unwrap(), b"secret"); }
    }
}
