//! Đưa ảnh ra ngoài: clipboard và tệp PNG/JPG/BMP.
use crate::geom::Rect;
use crate::gfx::{Frame, wide};
use crate::lang::tr;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::{
    EncoderParameter, EncoderParameterValueTypeLong, EncoderParameters, GdipCreateBitmapFromScan0,
    GdipDisposeImage, GdipSaveImageToFile, GdipSaveImageToStream, GpImage,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Com::StructuredStorage::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::core::{GUID, HRESULT};

/// Ảnh BGR 24 bit, hàng trên cùng trước, mỗi hàng đệm tròn 4 byte.
pub struct Image {
    pub w: i32,
    pub h: i32,
    stride: usize,
    data: Vec<u8>,
}

const fn encoder(id: u32) -> GUID {
    // Các bộ mã hoá có sẵn của GDI+ chỉ khác nhau ở nhóm đầu của CLSID.
    GUID::from_u128((id as u128) << 96 | 0x1A04_11D3_9A73_0000_F81E_F32E)
}
const PNG: GUID = encoder(0x557CF406);
const JPG: GUID = encoder(0x557CF401);
const BMP: GUID = encoder(0x557CF400);
const QUALITY: GUID = GUID::from_u128(0x1D5B_E4B5_FA4A_452D_9CDD_5DB3_5105_E7EB);

struct Bitmap(*mut GpImage);
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe { GdipDisposeImage(self.0) };
    }
}

impl Image {
    pub fn crop(f: &Frame, r: Rect) -> Image {
        let r = r.intersect(f.area());
        let stride = (r.w() as usize * 3 + 3) & !3;
        let mut data = vec![0u8; stride * r.h() as usize];
        let px = f.pixels();
        for (y, out) in (r.t..r.b).zip(data.chunks_exact_mut(stride)) {
            let row = &px[(y * f.w + r.l) as usize..(y * f.w + r.r) as usize];
            for (p, o) in row.iter().zip(out.chunks_exact_mut(3)) {
                o.copy_from_slice(&p.to_le_bytes()[..3]);
            }
        }
        Image {
            w: r.w(),
            h: r.h(),
            stride,
            data,
        }
    }

    /// Vẽ co giãn vào `r`.
    pub fn draw(&self, dc: HDC, r: Rect) {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biHeight: -self.h, // hàng đầu tiên nằm trên cùng
                ..self.header()
            },
            ..Default::default()
        };
        unsafe {
            let same = (r.w(), r.h()) == (self.w, self.h);
            SetStretchBltMode(dc, if same { COLORONCOLOR } else { HALFTONE });
            SetBrushOrgEx(dc, 0, 0, null_mut());
            StretchDIBits(
                dc,
                r.l,
                r.t,
                r.w(),
                r.h(),
                0,
                0,
                self.w,
                self.h,
                self.data.as_ptr() as _,
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }

    fn header(&self) -> BITMAPINFOHEADER {
        BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: self.w,
            biHeight: self.h,
            biPlanes: 1,
            biBitCount: 24,
            biSizeImage: self.data.len() as u32,
            ..Default::default()
        }
    }

    fn bitmap(&self) -> Option<Bitmap> {
        const FORMAT_24BPP_RGB: i32 = 0x21808;
        let mut b = null_mut();
        let ok = unsafe {
            GdipCreateBitmapFromScan0(
                self.w,
                self.h,
                self.stride as i32,
                FORMAT_24BPP_RGB,
                self.data.as_ptr(),
                &mut b,
            )
        };
        (ok == 0).then_some(Bitmap(b as _))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut quality = 92u32;
        let mut params = EncoderParameters {
            Count: 1,
            ..Default::default()
        };
        params.Parameter[0] = EncoderParameter {
            Guid: QUALITY,
            NumberOfValues: 1,
            Type: EncoderParameterValueTypeLong as u32,
            Value: &mut quality as *mut _ as _,
        };
        let (id, params): (GUID, *const EncoderParameters) = match ext.as_str() {
            "jpg" | "jpeg" => (JPG, &params),
            "bmp" => (BMP, null()),
            _ => (PNG, null()),
        };
        let bitmap = self.bitmap().ok_or(tr(
            "Không đủ bộ nhớ để tạo ảnh.",
            "Not enough memory to create the image.",
        ))?;
        let name = wide(&path.to_string_lossy());
        match unsafe { GdipSaveImageToFile(bitmap.0, name.as_ptr(), &id, params) } {
            0 => Ok(()),
            code => Err(format!(
                "{}\n{}\n(GDI+ {code})",
                tr("Không ghi được tệp:", "Could not write the file:"),
                path.display()
            )),
        }
    }

    fn png(&self) -> Option<Vec<u8>> {
        let bitmap = self.bitmap()?;
        unsafe {
            let mut stream = null_mut();
            if CreateStreamOnHGlobal(null_mut(), 1, &mut stream) != 0 {
                return None;
            }
            let mut out = None;
            if GdipSaveImageToStream(bitmap.0, stream, &PNG, null()) == 0 {
                // Vị trí ghi hiện tại là kích thước thật; vùng nhớ thường cấp dư.
                let mut len = 0u64;
                let mut mem = null_mut();
                if stream_seek(stream, &mut len) == 0 && GetHGlobalFromStream(stream, &mut mem) == 0
                {
                    let p = GlobalLock(mem) as *const u8;
                    if !p.is_null() {
                        out = Some(std::slice::from_raw_parts(p, len as usize).to_vec());
                        GlobalUnlock(mem);
                    }
                }
            }
            stream_release(stream);
            out
        }
    }

    /// CF_DIB: phần đầu BITMAPINFOHEADER rồi tới các hàng xếp từ dưới lên.
    fn dib(&self) -> Vec<u8> {
        let head = self.header();
        let head = unsafe {
            std::slice::from_raw_parts(&head as *const _ as *const u8, head.biSize as usize)
        };
        let mut v = Vec::with_capacity(head.len() + self.data.len());
        v.extend_from_slice(head);
        self.data
            .chunks_exact(self.stride)
            .rev()
            .for_each(|row| v.extend_from_slice(row));
        v
    }

    /// Đặt cả hai định dạng: DIB cho mọi ứng dụng, PNG cho trình duyệt và ứng dụng chat.
    pub fn copy(&self, owner: HWND) -> Result<(), String> {
        let png = self.png();
        with_clipboard(owner, || unsafe {
            let ok = put(CF_DIB as u32, &self.dib());
            if let Some(png) = &png {
                put(RegisterClipboardFormatW(wide("PNG").as_ptr()), png);
            }
            ok
        })
    }
}

// windows-sys không kèm giao diện COM, nên gọi thẳng hai hàm cần dùng trong vtable IStream.
unsafe fn stream_seek(s: *mut core::ffi::c_void, pos: &mut u64) -> HRESULT {
    type Seek = unsafe extern "system" fn(*mut core::ffi::c_void, i64, u32, *mut u64) -> HRESULT;
    const STREAM_SEEK_CUR: u32 = 1;
    unsafe {
        let vtable = *(s as *const *const *const core::ffi::c_void);
        let f: Seek = std::mem::transmute(*vtable.add(5));
        f(s, 0, STREAM_SEEK_CUR, pos)
    }
}
unsafe fn stream_release(s: *mut core::ffi::c_void) {
    type Release = unsafe extern "system" fn(*mut core::ffi::c_void) -> u32;
    unsafe {
        let vtable = *(s as *const *const *const core::ffi::c_void);
        let f: Release = std::mem::transmute(*vtable.add(2));
        f(s);
    }
}

fn with_clipboard(owner: HWND, f: impl FnOnce() -> bool) -> Result<(), String> {
    unsafe {
        // Ứng dụng khác (UniKey, trình quản lý clipboard) có thể đang giữ clipboard.
        for _ in 0..20 {
            if OpenClipboard(owner) != 0 {
                EmptyClipboard();
                let ok = f();
                CloseClipboard();
                return if ok {
                    Ok(())
                } else {
                    Err(tr(
                        "Không đủ bộ nhớ để sao chép ảnh.",
                        "Not enough memory to copy the image.",
                    )
                    .into())
                };
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }
    Err(tr(
        "Clipboard đang bị ứng dụng khác chiếm giữ. Hãy thử lại.",
        "Another app is holding the clipboard. Please try again.",
    )
    .into())
}

unsafe fn put(format: u32, bytes: &[u8]) -> bool {
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        let p = if mem.is_null() {
            null_mut()
        } else {
            GlobalLock(mem) as *mut u8
        };
        if p.is_null() {
            return false;
        }
        p.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        GlobalUnlock(mem);
        // Thành công thì hệ thống sở hữu vùng nhớ này.
        let ok = !SetClipboardData(format, mem as _).is_null();
        if !ok {
            GlobalFree(mem);
        }
        ok
    }
}

pub fn copy_text(owner: HWND, s: &str) -> Result<(), String> {
    let bytes: Vec<u8> = wide(s).iter().flat_map(|u| u.to_le_bytes()).collect();
    with_clipboard(owner, || unsafe { put(CF_UNICODETEXT as u32, &bytes) })
}

pub fn paste_text(owner: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(owner) == 0 {
            return None;
        }
        let mem = GetClipboardData(CF_UNICODETEXT as u32);
        let p = if mem.is_null() {
            null_mut()
        } else {
            GlobalLock(mem as _) as *const u16 as *mut u16
        };
        let mut out = None;
        if !p.is_null() {
            let max = GlobalSize(mem as _) / 2;
            let u = std::slice::from_raw_parts(p, max);
            let len = u.iter().position(|c| *c == 0).unwrap_or(max);
            out = Some(String::from_utf16_lossy(&u[..len]).replace("\r\n", "\n"));
            GlobalUnlock(mem as _);
        }
        CloseClipboard();
        out
    }
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let mut p = null_mut();
        let ok = SHGetKnownFolderPath(id, 0, null_mut(), &mut p) == 0;
        let out = (ok && !p.is_null()).then(|| {
            let len = (0..).take_while(|i| *p.add(*i) != 0).count();
            PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)))
        });
        CoTaskMemFree(p as _);
        out
    }
}

pub fn default_save_dir() -> PathBuf {
    known_folder(&FOLDERID_Pictures)
        .unwrap_or_else(std::env::temp_dir)
        .join("Screenshots")
}

pub fn config_path() -> PathBuf {
    let base = known_folder(&FOLDERID_RoamingAppData).unwrap_or_else(std::env::temp_dir);
    base.join("ChupManHinh").join("config.ini")
}

/// Tên tệp theo giờ máy, ví dụ `ChupManHinh_2026-12-24_16-41-05`.
pub fn file_stem() -> String {
    let mut t = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) };
    format!(
        "{}_{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        tr("ChupManHinh", "Screenshot"),
        t.wYear,
        t.wMonth,
        t.wDay,
        t.wHour,
        t.wMinute,
        t.wSecond
    )
}

/// Đường dẫn PNG chưa tồn tại, để hai ảnh trong cùng một giây không đè lên nhau.
pub fn fresh_path(dir: &Path) -> PathBuf {
    let stem = file_stem();
    let mut path = dir.join(format!("{stem}.png"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem}_{n}.png"));
        n += 1;
    }
    path
}
