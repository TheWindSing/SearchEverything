fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("app.ico")
            .set("ProductName", "Search Everything")
            .set("FileDescription", "Search Everything (powered by Rust) - instant file search incl. cloud drives")
            .set("CompanyName", "Dr. Ahmed Mortuza Saleque")
            .set("LegalCopyright", "Dr. Ahmed Mortuza Saleque")
            .set("OriginalFilename", "EverythingRust.exe");
        res.compile().expect("resource compile");
    }
}
