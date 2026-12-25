//! Ngôn ngữ giao diện. Hai bản dịch nằm cạnh nhau ngay tại chỗ dùng: `tr("Đóng", "Close")`,
//! nên không thể thêm chuỗi mới mà quên một ngôn ngữ.
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Vi,
    En,
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set(lang: Lang) {
    ENGLISH.store(lang == Lang::En, Ordering::Relaxed);
}

pub fn current() -> Lang {
    if ENGLISH.load(Ordering::Relaxed) {
        Lang::En
    } else {
        Lang::Vi
    }
}

pub fn tr<'a>(vi: &'a str, en: &'a str) -> &'a str {
    match current() {
        Lang::Vi => vi,
        Lang::En => en,
    }
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Vi => "vi",
            Lang::En => "en",
        }
    }
    pub fn parse(s: &str) -> Option<Lang> {
        [Lang::Vi, Lang::En]
            .into_iter()
            .find(|l| l.code().eq_ignore_ascii_case(s))
    }
}
