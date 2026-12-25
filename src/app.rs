//! Khay hệ thống, phím tắt toàn cục và vòng đời ứng dụng.
use crate::capture;
use crate::config::*;
use crate::gfx::{self, wide};
use crate::lang::{self, Lang, tr};
use crate::output::{self, Image};
use crate::overlay::{self, Mode, report};
use crate::pin;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Globalization::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "ChupManHinhMain";
/// Tên hiển thị của ứng dụng.
pub fn name() -> &'static str {
    tr("Chụp Màn Hình", "Screen Capture")
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "ChupManHinh";
/// Khởi động cùng Windows thì chạy im lặng, không hiện thông báo chào.
const QUIET: &str = "--quiet";

const WM_TRAY: u32 = WM_APP + 1;
const WM_CAPTURE: u32 = WM_APP + 2;

// Vừa là mã lệnh menu, vừa là mã phím tắt và mã hẹn giờ của từng kiểu chụp.
const REGION: usize = 1;
const FULL: usize = 2;
const WINDOW: usize = 3;
const DELAYED: usize = 4;
const LAST: usize = 5;
const OPEN_DIR: usize = 10;
const AUTO_SAVE: usize = 11;
const AUTO_START: usize = 12;
const TAKE_PRTSC: usize = 13;
const CLOSE_PINS: usize = 15;
const WEBSITE: usize = 16;
const LANG_VI: usize = 17;
const LANG_EN: usize = 18;

const WEBSITE_URL: &str = "https://premiumvns.com";
const QUIT: usize = 14;
const PRESET: usize = 100;

const PRESETS: [&str; 5] = ["PrtSc", "Ctrl+Shift+A", "Ctrl+Alt+A", "F1", "Ctrl+PrtSc"];

thread_local! {
    static CONFIG: RefCell<Config> = RefCell::new(Config::default());
    static MAIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

fn config() -> Config {
    CONFIG.with_borrow(Clone::clone)
}

/// Sửa cấu hình; chỉ ghi đĩa khi thật sự có thay đổi.
fn update_config(f: &dyn Fn(&mut Config)) {
    let old = config();
    let mut new = old.clone();
    f(&mut new);
    if new != old {
        let path = output::config_path();
        let _ = path.parent().map(std::fs::create_dir_all);
        // Không ghi được cấu hình thì vẫn dùng bình thường tới khi thoát.
        let _ = std::fs::write(path, new.to_text());
        CONFIG.set(new);
    }
}

fn save_dir() -> PathBuf {
    let c = config();
    if c.save_dir.is_empty() {
        output::default_save_dir()
    } else {
        c.save_dir.into()
    }
}

pub fn run() {
    let quiet = std::env::args().any(|a| a == QUIET);
    unsafe {
        // Manifest đã khai báo; gọi lại phòng khi exe được đóng gói mất manifest.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        CreateMutexW(null(), 1, wide("ChupManHinh.SingleInstance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Mở lần hai nghĩa là "chụp đi": nhường quyền cho bản đang chạy.
            let other = FindWindowW(wide(CLASS).as_ptr(), null());
            if !other.is_null() && !quiet {
                let mut pid = 0;
                GetWindowThreadProcessId(other, &mut pid);
                AllowSetForegroundWindow(pid);
                PostMessageW(other, WM_CAPTURE, REGION, 0);
            }
            return;
        }
        if !gfx::init() {
            return report(
                null_mut(),
                Err(tr("Không khởi động được GDI+.", "Could not start GDI+.").into()),
            );
        }
        // Đã có cấu hình mà chưa ghi ngôn ngữ là người dùng bản cũ, vốn chỉ có tiếng Việt.
        let first_run = match std::fs::read_to_string(output::config_path()) {
            Ok(text) => {
                CONFIG.set(Config::parse(&text));
                Lang::Vi
            }
            Err(_) => guess_lang(),
        };
        lang::set(config().lang.unwrap_or(first_run));
        let chosen = lang::current();
        update_config(&|c| c.lang = Some(chosen));
        overlay::register(update_config);
        pin::register();

        let (class, title) = (wide(CLASS), wide(name()));
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance as _,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        // Cửa sổ ẩn thường chứ không phải message-only, để nhận được TaskbarCreated.
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance as _,
            null(),
        );
        if hwnd.is_null() {
            return report(
                null_mut(),
                Err(tr("Không khởi động được ứng dụng.", "Could not start the app.").into()),
            );
        }
        MAIN.set(hwnd);
        TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));

        let failed = register_hotkeys(hwnd);
        tray(NIM_ADD, None);
        if !failed.is_empty() {
            warn_hotkeys(&failed);
        } else if !quiet {
            let key = config().region;
            tray(
                NIM_MODIFY,
                Some(tr(
                    &format!("Nhấn {key} để chụp vùng màn hình."),
                    &format!("Press {key} to capture an area."),
                )),
            );
        }
        if autostart_enabled() {
            set_autostart(true); // exe có thể đã bị dời sang thư mục khác
        }

        offer_prtsc(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Nhiều người Việt dùng Windows tiếng Anh, nên xét cả vùng và định dạng ngày giờ
/// chứ không chỉ ngôn ngữ hiển thị.
fn guess_lang() -> Lang {
    const VIETNAMESE: u16 = 0x2A;
    const VIETNAM: i32 = 251;
    let vietnamese = unsafe {
        GetUserDefaultUILanguage() & 0x3FF == VIETNAMESE
            || GetUserDefaultLangID() & 0x3FF == VIETNAMESE
            || GetUserGeoID(GEOCLASS_NATION as _) == VIETNAM
    };
    if vietnamese { Lang::Vi } else { Lang::En }
}

/// Đăng ký lại mọi phím tắt, trả về những phím bị ứng dụng khác chiếm.
fn register_hotkeys(hwnd: HWND) -> Vec<Hotkey> {
    let c = config();
    let all = [
        (REGION, c.region),
        (FULL, c.full),
        (WINDOW, c.window),
        (LAST, c.last),
    ];
    let mut failed = Vec::new();
    for (id, _) in all {
        unsafe { UnregisterHotKey(hwnd, id as i32) };
    }
    for (id, k) in all {
        if unsafe { RegisterHotKey(hwnd, id as i32, k.mods | MOD_NOREPEAT, k.vk) } == 0 {
            failed.push(k);
        }
    }
    failed
}

fn warn_hotkeys(failed: &[Hotkey]) {
    let list = failed
        .iter()
        .map(Hotkey::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let vi = format!(
        "Phím {list} đang bị ứng dụng khác dùng. Bấm vào biểu tượng này để chụp, \
         hoặc bấm chuột phải để đổi phím."
    );
    let en = format!(
        "{list} is in use by another app. Click this icon to capture, \
         or right-click to change the key."
    );
    let text = tr(&vi, &en);
    tray(NIM_MODIFY, Some(text));
}

fn tray(action: NOTIFY_ICON_MESSAGE, balloon: Option<&str>) {
    fn fill(dst: &mut [u16], s: &str) {
        let u: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
        dst[..u.len()].copy_from_slice(&u);
    }
    unsafe {
        let mut d = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: MAIN.get(),
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: LoadIconW(GetModuleHandleW(null()) as _, 1 as _),
            ..Default::default()
        };
        fill(&mut d.szTip, &format!("{} ({})", name(), config().region));
        if let Some(text) = balloon {
            d.uFlags |= NIF_INFO;
            d.dwInfoFlags = NIIF_INFO;
            fill(&mut d.szInfoTitle, name());
            fill(&mut d.szInfo, text);
        }
        Shell_NotifyIconW(action, &d);
    }
}

fn capture(mode: Mode) {
    if overlay::is_open() {
        return;
    }
    let result = capture::take()
        .ok_or_else(|| {
            tr(
                "Windows không cho chụp màn hình lúc này.",
                "Windows is not allowing screen capture right now.",
            )
            .to_string()
        })
        .and_then(|shot| overlay::open(shot, mode, &config()));
    report(null_mut(), result);
}

/// Sao chép ảnh, kèm lưu một bản nếu người dùng đã bật.
pub fn deliver(img: Image) {
    report(null_mut(), img.copy(MAIN.get()));
    if config().auto_save {
        let dir = save_dir();
        let saved = std::fs::create_dir_all(&dir)
            .map_err(|e| {
                format!(
                    "{} {}:\n{e}",
                    tr("Không tạo được thư mục", "Could not create the folder"),
                    dir.display()
                )
            })
            .and_then(|_| img.save(&output::fresh_path(&dir)));
        report(null_mut(), saved);
    }
}

pub fn ask_save_path(owner: HWND) -> Option<PathBuf> {
    let dir = save_dir();
    let _ = std::fs::create_dir_all(&dir);
    let (dir, title) = (
        wide(&dir.to_string_lossy()),
        wide(tr("Lưu ảnh chụp", "Save screenshot")),
    );
    let filter = wide(tr(
        "Ảnh PNG\0*.png\0Ảnh JPG\0*.jpg;*.jpeg\0Ảnh BMP\0*.bmp\0",
        "PNG image\0*.png\0JPG image\0*.jpg;*.jpeg\0BMP image\0*.bmp\0",
    ));
    let ext = wide("png");
    let mut name = wide(&output::file_stem());
    name.resize(4096, 0);
    let mut d = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as u32,
        lpstrInitialDir: dir.as_ptr(),
        lpstrTitle: title.as_ptr(),
        // Có lpstrDefExt thì hộp thoại tự thêm đuôi theo loại tệp đang chọn.
        lpstrDefExt: ext.as_ptr(),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY,
        ..Default::default()
    };
    if unsafe { GetSaveFileNameW(&mut d) } == 0 {
        return None;
    }
    let len = name.iter().position(|c| *c == 0).unwrap_or(name.len());
    let path = PathBuf::from(String::from_utf16_lossy(&name[..len]));
    if let Some(parent) = path.parent() {
        let parent = parent.to_string_lossy().into_owned();
        update_config(&|c| c.save_dir = parent.clone());
    }
    Some(path)
}

fn autostart_command() -> Option<String> {
    Some(format!(
        "\"{}\" {QUIET}",
        std::env::current_exe().ok()?.display()
    ))
}

fn autostart_enabled() -> bool {
    let (key, name) = (wide(RUN_KEY), wide(RUN_VALUE));
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == ERROR_SUCCESS
    }
}

fn set_autostart(on: bool) {
    let Some(cmd) = autostart_command() else {
        return;
    };
    let (key, name, cmd) = (wide(RUN_KEY), wide(RUN_VALUE), wide(&cmd));
    unsafe {
        if on {
            let bytes = (cmd.len() * 2) as u32;
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                cmd.as_ptr() as _,
                bytes,
            );
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr());
        }
    }
}

const KEYBOARD_KEY: &str = r"Control Panel\Keyboard";
const SNIPPING_VALUE: &str = "PrintScreenKeyForSnippingEnabled";

fn read_dword(key: &str, name: &str) -> Option<u32> {
    let (key, name) = (wide(key), wide(name));
    let (mut v, mut len) = (0u32, 4u32);
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            &mut v as *mut _ as _,
            &mut len,
        )
    };
    (code == ERROR_SUCCESS).then_some(v)
}

fn is_windows_11() -> bool {
    let key = wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let name = wide("CurrentBuildNumber");
    let mut buf = [0u16; 16];
    let mut len = size_of_val(&buf) as u32;
    let code = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr() as _,
            &mut len,
        )
    };
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    let build = String::from_utf16_lossy(&buf[..end]).parse().unwrap_or(0);
    code == ERROR_SUCCESS && build >= 22000
}

/// Snipping Tool có đang giữ phím PrtSc không; `None` nếu Windows này không có mục đó.
/// Windows 11 bật sẵn khi chưa có giá trị trong registry, Windows 10 thì tắt.
fn snipping_owns_prtsc() -> Option<bool> {
    match read_dword(KEYBOARD_KEY, SNIPPING_VALUE) {
        Some(v) => Some(v != 0),
        None => is_windows_11().then_some(true),
    }
}

/// Chính là công tắc "Use the Print screen key…" trong Cài đặt Windows.
fn give_prtsc_to_snipping(hwnd: HWND, on: bool) {
    let (key, name, value) = (wide(KEYBOARD_KEY), wide(SNIPPING_VALUE), on as u32);
    let code = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_DWORD,
            &value as *const _ as _,
            4,
        )
    };
    if code != ERROR_SUCCESS {
        let e = tr(
            "Không đổi được thiết lập phím PrtSc của Windows.",
            "Could not change the Windows PrtSc setting.",
        );
        return report(null_mut(), Err(e.into()));
    }
    let failed = register_hotkeys(hwnd);
    if on {
        tray(
            NIM_MODIFY,
            Some(tr(
                "Đã trả phím PrtSc cho Snipping Tool.",
                "PrtSc was given back to Snipping Tool.",
            )),
        );
    } else if failed.is_empty() {
        let text = tr(
            "Đã nhận phím PrtSc. Nếu Snipping Tool vẫn hiện, hãy đăng xuất \
             Windows rồi đăng nhập lại.",
            "PrtSc now opens Screen Capture. If Snipping Tool still appears, sign out of \
             Windows and sign in again.",
        );
        tray(NIM_MODIFY, Some(text));
    } else {
        warn_hotkeys(&failed);
    }
}

/// Hỏi đúng một lần, chỉ khi app muốn dùng PrtSc mà Windows đang dành cho Snipping Tool.
fn offer_prtsc(hwnd: HWND) {
    let c = config();
    let wants = c.region == Config::default().region;
    if c.asked_prtsc || !wants || snipping_owns_prtsc() != Some(true) {
        return;
    }
    update_config(&|c| c.asked_prtsc = true);
    let text = tr(
        "Windows đang dành phím PrtSc cho Snipping Tool.\n\n\
         Dùng phím này cho Chụp Màn Hình?\n\n\
         Có thể đổi lại bất cứ lúc nào trong menu ở khay hệ thống.",
        "Windows is reserving PrtSc for Snipping Tool.\n\n\
         Use this key for Screen Capture instead?\n\n\
         You can change this at any time in the tray menu.",
    );
    let flags = MB_YESNO | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND;
    let answer = unsafe {
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            wide(name()).as_ptr(),
            flags,
        )
    };
    if answer == IDYES {
        give_prtsc_to_snipping(hwnd, false);
    }
}

fn show_menu(hwnd: HWND) {
    let c = config();
    unsafe {
        let menu = CreatePopupMenu();
        let keys = CreatePopupMenu();
        let add = |m: HMENU, id: usize, text: &str, checked: bool| {
            let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
            AppendMenuW(m, flags, id, wide(text).as_ptr());
        };
        let line = || AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(
            menu,
            REGION,
            &format!("{}\t{}", tr("Chụp vùng", "Capture area"), c.region),
            false,
        );
        add(
            menu,
            FULL,
            &format!(
                "{}\t{}",
                tr("Chụp toàn màn hình", "Capture full screen"),
                c.full
            ),
            false,
        );
        add(
            menu,
            WINDOW,
            &format!(
                "{}\t{}",
                tr("Chụp cửa sổ đang mở", "Capture active window"),
                c.window
            ),
            false,
        );
        add(
            menu,
            LAST,
            &format!(
                "{}\t{}",
                tr("Chụp lại vùng vừa rồi", "Capture last area again"),
                c.last
            ),
            false,
        );
        add(
            menu,
            DELAYED,
            tr("Chụp vùng sau 3 giây", "Capture area in 3 seconds"),
            false,
        );
        if pin::any() {
            add(
                menu,
                CLOSE_PINS,
                tr("Đóng mọi ảnh ghim", "Close all pinned images"),
                false,
            );
        }
        line();
        add(
            menu,
            OPEN_DIR,
            tr("Mở thư mục ảnh", "Open image folder"),
            false,
        );
        add(
            menu,
            AUTO_SAVE,
            tr(
                "Tự lưu một bản khi sao chép",
                "Also save a file when copying",
            ),
            c.auto_save,
        );
        line();
        for (i, k) in PRESETS.iter().enumerate() {
            add(keys, PRESET + i, k, Hotkey::parse(k) == Some(c.region));
        }
        AppendMenuW(
            menu,
            MF_POPUP,
            keys as usize,
            wide(tr("Phím chụp vùng", "Area capture key")).as_ptr(),
        );
        if let Some(owned) = snipping_owns_prtsc() {
            add(
                menu,
                TAKE_PRTSC,
                tr(
                    "Dùng PrtSc thay Snipping Tool",
                    "Use PrtSc instead of Snipping Tool",
                ),
                !owned,
            );
        }
        add(
            menu,
            AUTO_START,
            tr("Khởi động cùng Windows", "Start with Windows"),
            autostart_enabled(),
        );
        line();
        let langs = CreatePopupMenu();
        add(langs, LANG_VI, "Tiếng Việt", lang::current() == Lang::Vi);
        add(langs, LANG_EN, "English", lang::current() == Lang::En);
        // Ghi cả hai thứ tiếng để ai lỡ đổi nhầm vẫn tìm được đường quay lại.
        let title = wide("Ngôn ngữ / Language");
        AppendMenuW(menu, MF_POPUP, langs as usize, title.as_ptr());
        let about = CreatePopupMenu();
        let version = wide(&format!("{} {}", name(), env!("CARGO_PKG_VERSION")));
        AppendMenuW(about, MF_STRING | MF_GRAYED, 0, version.as_ptr());
        let author = wide(tr("Tác giả: Premiumvns", "Author: Premiumvns"));
        AppendMenuW(about, MF_STRING | MF_GRAYED, 0, author.as_ptr());
        add(about, WEBSITE, "Website: premiumvns.com", false);
        AppendMenuW(
            menu,
            MF_POPUP,
            about as usize,
            wide(tr("Giới thiệu", "About")).as_ptr(),
        );
        add(menu, QUIT, tr("Thoát", "Exit"), false);
        SetMenuDefaultItem(menu, REGION as u32, 0);

        let mut p = POINT::default();
        GetCursorPos(&mut p);
        // Thiếu hai lệnh bao quanh này, menu sẽ không tự đóng khi bấm ra ngoài.
        SetForegroundWindow(hwnd);
        TrackPopupMenu(menu, TPM_RIGHTBUTTON, p.x, p.y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }
}

fn mode_of(id: usize) -> Option<Mode> {
    match id {
        REGION | DELAYED => Some(Mode::Region),
        FULL => Some(Mode::FullScreen),
        WINDOW => Some(Mode::ActiveWindow),
        LAST => Some(Mode::LastArea),
        _ => None,
    }
}

fn menu_command(hwnd: HWND, id: usize) {
    match id {
        // Chờ menu mờ hẳn để nó không lọt vào ảnh.
        REGION | FULL | WINDOW | LAST => unsafe {
            SetTimer(hwnd, id, 250, None);
        },
        DELAYED => unsafe {
            SetTimer(hwnd, id, 3000, None);
        },
        OPEN_DIR => {
            let dir = save_dir();
            let _ = std::fs::create_dir_all(&dir);
            shell_open(&dir.to_string_lossy());
        }
        AUTO_SAVE => update_config(&|c| c.auto_save = !c.auto_save),
        AUTO_START => set_autostart(!autostart_enabled()),
        TAKE_PRTSC => give_prtsc_to_snipping(hwnd, snipping_owns_prtsc() == Some(false)),
        CLOSE_PINS => pin::close_all(),
        LANG_VI | LANG_EN => {
            let new = if id == LANG_VI { Lang::Vi } else { Lang::En };
            lang::set(new);
            update_config(&|c| c.lang = Some(new));
            tray(NIM_MODIFY, None);
        }
        WEBSITE => shell_open(WEBSITE_URL),
        QUIT => unsafe {
            DestroyWindow(hwnd);
        },
        _ => {
            if let Some(k) = PRESETS
                .get(id.wrapping_sub(PRESET))
                .and_then(|s| Hotkey::parse(s))
            {
                update_config(&|c| {
                    // Hai kiểu chụp không dùng chung một phím: đổi chỗ cho nhau.
                    let old = c.region;
                    for other in [&mut c.full, &mut c.window, &mut c.last] {
                        if *other == k {
                            *other = old;
                        }
                    }
                    c.region = k;
                });
                let failed = register_hotkeys(hwnd);
                tray(NIM_MODIFY, None);
                if !failed.is_empty() {
                    warn_hotkeys(&failed);
                }
            }
        }
    }
}

fn shell_open(target: &str) {
    let (verb, target) = (wide("open"), wide(target));
    unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY | WM_CAPTURE => {
            if let Some(m) = mode_of(wp) {
                capture(m);
            }
        }
        WM_TIMER => {
            unsafe { KillTimer(hwnd, wp) };
            if let Some(m) = mode_of(wp) {
                capture(m);
            }
        }
        WM_TRAY => match lp as u32 {
            WM_LBUTTONUP => capture(Mode::Region),
            WM_RBUTTONUP if !overlay::is_open() => show_menu(hwnd),
            _ => {}
        },
        WM_COMMAND => menu_command(hwnd, wp & 0xFFFF),
        WM_DESTROY => {
            tray(NIM_DELETE, None);
            unsafe { PostQuitMessage(0) };
        }
        // Explorer khởi động lại thì mọi biểu tượng khay bị xoá, phải thêm lại.
        m if m != 0 && m == TASKBAR_CREATED.get() => tray(NIM_ADD, None),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    0
}
