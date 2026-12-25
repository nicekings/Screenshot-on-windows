//! Cấu hình người dùng, lưu dạng `khoá=giá trị` trong config.ini.
use crate::geom::{Rect, rect};
use crate::lang::Lang;
use crate::model::COLORS;

pub const MOD_ALT: u32 = 1;
pub const MOD_CTRL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;
const VK_SNAPSHOT: u32 = 0x2C;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub mods: u32,
    pub vk: u32,
}

const MODS: [(&str, u32); 4] = [
    ("Ctrl", MOD_CTRL),
    ("Alt", MOD_ALT),
    ("Shift", MOD_SHIFT),
    ("Win", MOD_WIN),
];

impl Hotkey {
    /// Đọc dạng "Ctrl+Shift+A", "PrtSc", "F1".
    pub fn parse(s: &str) -> Option<Hotkey> {
        let mut parts: Vec<&str> = s.split('+').map(str::trim).collect();
        let key = parts.pop()?.to_ascii_uppercase();
        let mut mods = 0;
        for p in parts {
            mods |= MODS.iter().find(|(n, _)| n.eq_ignore_ascii_case(p))?.1;
        }
        let vk = match key.as_bytes() {
            b"PRTSC" | b"PRINTSCREEN" => VK_SNAPSHOT,
            [c @ (b'A'..=b'Z' | b'0'..=b'9')] => *c as u32,
            [b'F', ..] => {
                let n: u32 = key[1..].parse().ok().filter(|n| (1..=24).contains(n))?;
                0x6F + n
            }
            _ => return None,
        };
        // Chữ hoặc số đứng một mình sẽ chặn luôn việc gõ phím đó ở mọi nơi.
        if key.len() == 1 && mods & !MOD_SHIFT == 0 {
            return None;
        }
        Some(Hotkey { mods, vk })
    }
}

impl std::fmt::Display for Hotkey {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        for (name, bit) in MODS {
            if self.mods & bit != 0 {
                write!(f, "{name}+")?;
            }
        }
        match self.vk {
            VK_SNAPSHOT => write!(f, "PrtSc"),
            0x70..=0x87 => write!(f, "F{}", self.vk - 0x6F),
            c => write!(f, "{}", c as u8 as char),
        }
    }
}

fn parse_rect(s: &str) -> Option<Rect> {
    let v: Vec<i32> = s.split(',').map_while(|n| n.trim().parse().ok()).collect();
    let [l, t, r, b] = v[..] else { return None };
    // Giới hạn để số rác trong tệp không làm tràn phép tính về sau.
    let sane = v.iter().all(|n| n.abs() < 1_000_000) && l < r && t < b;
    sane.then(|| rect(l, t, r, b))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub region: Hotkey,
    pub full: Hotkey,
    pub window: Hotkey,
    pub last: Hotkey,
    pub color: usize,
    pub highlight: usize,
    pub level: usize,
    pub auto_save: bool,
    /// Vùng chụp gần nhất, theo toạ độ màn hình.
    pub last_area: Option<Rect>,
    /// Đã hỏi về phím PrtSc của Windows 11 rồi thì không hỏi lại.
    pub asked_prtsc: bool,
    /// Chưa chọn thì đoán theo Windows.
    pub lang: Option<Lang>,
    /// Rỗng nghĩa là thư mục Ảnh\Screenshots.
    pub save_dir: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            region: Hotkey {
                mods: 0,
                vk: VK_SNAPSHOT,
            },
            full: Hotkey {
                mods: MOD_CTRL,
                vk: VK_SNAPSHOT,
            },
            window: Hotkey {
                mods: MOD_ALT,
                vk: VK_SNAPSHOT,
            },
            last: Hotkey {
                mods: MOD_SHIFT,
                vk: VK_SNAPSHOT,
            },
            color: 0,
            highlight: 2,
            level: 1,
            auto_save: false,
            last_area: None,
            asked_prtsc: false,
            lang: None,
            save_dir: String::new(),
        }
    }
}

impl Config {
    /// Giá trị sai hoặc thiếu thì giữ mặc định, để một dòng hỏng không làm mất cả cấu hình.
    pub fn parse(text: &str) -> Config {
        let mut c = Config::default();
        let index =
            |v: &str, len: usize, old: usize| v.parse().ok().filter(|i| *i < len).unwrap_or(old);
        for line in text.trim_start_matches('\u{feff}').lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "phim_chup_vung" => c.region = Hotkey::parse(v).unwrap_or(c.region),
                "phim_toan_man_hinh" => c.full = Hotkey::parse(v).unwrap_or(c.full),
                "phim_cua_so" => c.window = Hotkey::parse(v).unwrap_or(c.window),
                "phim_vung_cu" => c.last = Hotkey::parse(v).unwrap_or(c.last),
                "vung_cu" => c.last_area = parse_rect(v),
                "da_hoi_prtsc" => c.asked_prtsc = v == "1",
                "ngon_ngu" => c.lang = Lang::parse(v),
                "mau" => c.color = index(v, COLORS.len(), c.color),
                "mau_da_quang" => c.highlight = index(v, COLORS.len(), c.highlight),
                "net" => c.level = index(v, 3, c.level),
                "tu_luu" => c.auto_save = v == "1",
                "thu_muc" => c.save_dir = v.to_string(),
                _ => {}
            }
        }
        c
    }

    pub fn to_text(&self) -> String {
        let area = self.last_area.map_or(String::new(), |r| {
            format!("{},{},{},{}", r.l, r.t, r.r, r.b)
        });
        format!(
            "phim_chup_vung={}\r\nphim_toan_man_hinh={}\r\nphim_cua_so={}\r\nmau={}\r\n\
             mau_da_quang={}\r\nnet={}\r\ntu_luu={}\r\nthu_muc={}\r\nphim_vung_cu={}\r\n\
             vung_cu={}\r\nda_hoi_prtsc={}\r\nngon_ngu={}\r\n",
            self.region,
            self.full,
            self.window,
            self.color,
            self.highlight,
            self.level,
            self.auto_save as u8,
            self.save_dir,
            self.last,
            area,
            self.asked_prtsc as u8,
            self.lang.map_or("", Lang::code)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys_round_trip() {
        for s in [
            "PrtSc",
            "Ctrl+PrtSc",
            "Ctrl+Shift+A",
            "Ctrl+Alt+9",
            "F1",
            "Win+F24",
        ] {
            assert_eq!(Hotkey::parse(s).unwrap().to_string(), s);
        }
        assert_eq!(
            Hotkey::parse("shift + ctrl + a"),
            Hotkey::parse("Ctrl+Shift+A")
        );
    }

    #[test]
    fn rejects_bad_or_dangerous_hotkeys() {
        for s in [
            "", "A", "Shift+A", "Ctrl+", "F0", "F25", "Foo+A", "Ctrl+É", "F",
        ] {
            assert_eq!(Hotkey::parse(s), None, "{s}");
        }
    }

    #[test]
    fn config_round_trip() {
        let c = Config {
            region: Hotkey::parse("Ctrl+Shift+A").unwrap(),
            color: 4,
            auto_save: true,
            last_area: Some(rect(-1280, 10, -20, 700)),
            asked_prtsc: true,
            lang: Some(Lang::En),
            save_dir: r"D:\Ảnh chụp = mới".into(),
            ..Config::default()
        };
        assert_eq!(Config::parse(&c.to_text()), c);
    }

    #[test]
    fn rejects_broken_areas() {
        for s in [
            "",
            "1,2,3",
            "1,2,3,4,5",
            "9,9,1,1",
            "0,0,x,5",
            "0,0,2000000000,5",
        ] {
            assert_eq!(parse_rect(s), None, "{s}");
        }
    }

    #[test]
    fn broken_values_fall_back() {
        let c = Config::parse("\u{feff}mau=99\nnet=x\nphim_chup_vung=A\nrác\n\ntu_luu=1");
        assert_eq!(
            c,
            Config {
                auto_save: true,
                ..Config::default()
            }
        );
    }
}
