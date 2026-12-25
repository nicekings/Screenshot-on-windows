//! Lõi thuần Rust (geom, model, textedit, toolbar, config) không gọi API Windows
//! nên test được trên mọi hệ điều hành; phần còn lại là lớp Win32.
// HWND là mã định danh do hệ thống kiểm tra, không phải con trỏ được đọc trong tiến trình.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

pub mod config;
pub mod geom;
pub mod lang;
pub mod model;
pub mod textedit;
pub mod toolbar;

#[cfg(windows)]
pub mod app;
#[cfg(windows)]
pub mod capture;
#[cfg(windows)]
pub mod gfx;
#[cfg(windows)]
pub mod output;
#[cfg(windows)]
pub mod overlay;
#[cfg(windows)]
pub mod pin;
#[cfg(windows)]
pub mod render;
