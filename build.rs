fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    // Biểu tượng, manifest và thông tin phiên bản chỉ có nghĩa với file .exe.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico")
            .set_manifest_file("assets/app.manifest")
            .set("CompanyName", "Premiumvns")
            .set("ProductName", "Chụp Màn Hình")
            .set("FileDescription", "Chụp Màn Hình (Screen Capture)");
        res.compile()
            .expect("không biên dịch được resource của Windows");
    }
}
