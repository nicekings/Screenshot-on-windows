#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() {
    chup_man_hinh::app::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Ứng dụng này chỉ chạy trên Windows.");
}
