fn main() {
    // public endpoints, dummy data only
    match ev_cloud::http::get_json("https://api.github.com/zen", &[], None) { Ok(v) => println!("unexpected json {v}"), Err(e) => println!("GET non-json (expected parse error): {}", &e[..e.len().min(80)]) }
    match ev_cloud::http::get_json("https://api.github.com/", &[("x", "a b&c")], None) { Ok(v) => println!("GET json ok, keys: {}", v.as_object().map_or(0, |o| o.len())), Err(e) => println!("GET failed: {e}") }
    match ev_cloud::http::post_form("https://httpbin.org/post", &[("grant_type", "test"), ("v", "a b&c=d")]) { Ok(v) => println!("POST form ok, echoed form: {}", v["form"]), Err(e) => println!("POST form failed: {e}") }
    match ev_cloud::http::post_json("https://httpbin.org/post", "Bearer dummy", &serde_json::json!({"path": "", "n": 1})) { Ok(v) => println!("POST json ok, echoed: {} auth: {}", v["json"], v["headers"]["Authorization"]), Err(e) => println!("POST json failed: {e}") }
    match ev_cloud::http::get_json("https://httpbin.org/status/403", &[], None) { Ok(_) => println!("?"), Err(e) => println!("403 handled: {e}") }
}
