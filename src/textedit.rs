//! Bộ đệm soạn chữ tối giản cho công cụ Text.

#[derive(Default, Debug, Clone)]
pub struct TextEdit {
    pub text: String,
    /// Vị trí con trỏ (byte), luôn nằm ở ranh giới ký tự.
    pub caret: usize,
}

impl TextEdit {
    pub fn new(text: String) -> Self {
        let caret = text.len();
        TextEdit { text, caret }
    }

    pub fn insert(&mut self, s: &str) {
        self.text.insert_str(self.caret, s);
        self.caret += s.len();
    }

    /// Thay phần trước con trỏ; dùng để gộp dấu tổ hợp (bàn phím tiếng Việt của
    /// Windows gửi "ê" rồi mới tới dấu sắc rời) thành ký tự dựng sẵn.
    pub fn map_before_caret(&mut self, f: impl FnOnce(&str) -> String) {
        let head = f(&self.text[..self.caret]);
        self.text.replace_range(..self.caret, &head);
        self.caret = head.len();
    }

    fn prev(&self) -> usize {
        self.text[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }
    fn next(&self) -> usize {
        self.caret
            + self.text[self.caret..]
                .chars()
                .next()
                .map_or(0, char::len_utf8)
    }
    fn line_start(&self) -> usize {
        self.text[..self.caret].rfind('\n').map_or(0, |i| i + 1)
    }

    pub fn backspace(&mut self) {
        let p = self.prev();
        self.text.replace_range(p..self.caret, "");
        self.caret = p;
    }
    pub fn delete(&mut self) {
        let n = self.next();
        self.text.replace_range(self.caret..n, "");
    }
    pub fn left(&mut self) {
        self.caret = self.prev();
    }
    pub fn right(&mut self) {
        self.caret = self.next();
    }
    pub fn home(&mut self) {
        self.caret = self.line_start();
    }
    pub fn end(&mut self) {
        self.caret += self.text[self.caret..]
            .find('\n')
            .unwrap_or(self.text.len() - self.caret);
    }

    /// (Số thứ tự dòng, phần chữ trong dòng nằm trước con trỏ).
    pub fn caret_line(&self) -> (usize, &str) {
        let line = self.text[..self.caret].matches('\n').count();
        (line, &self.text[self.line_start()..self.caret])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_vietnamese_by_character() {
        let mut e = TextEdit::new("Bấm đ".into());
        e.insert("ây");
        assert_eq!(e.text, "Bấm đây");
        e.backspace();
        e.backspace();
        e.backspace();
        assert_eq!(e.text, "Bấm ");
        e.home();
        e.delete();
        assert_eq!((e.text.as_str(), e.caret), ("ấm ", 0));
        e.right();
        assert_eq!(e.caret, "ấ".len());
        e.left();
        e.backspace();
        assert_eq!(e.text, "ấm ");
    }

    #[test]
    fn unikey_replaces_with_backspaces() {
        // UniKey gõ "dd" bằng cách gửi Backspace rồi "đ".
        let mut e = TextEdit::new("d".into());
        e.backspace();
        e.insert("đ");
        assert_eq!(e.text, "đ");
    }

    #[test]
    fn lines() {
        let mut e = TextEdit::new("một\nhai ba".into());
        e.left();
        assert_eq!(e.caret_line(), (1, "hai b"));
        e.home();
        assert_eq!(e.caret_line(), (1, ""));
        e.left();
        assert_eq!(e.caret_line(), (0, "một"));
        e.home();
        e.end();
        assert_eq!(e.caret_line(), (0, "một"));
    }

    #[test]
    fn compose_before_caret() {
        let mut e = TextEdit::new("e\u{301}!".into());
        e.left();
        e.map_before_caret(|s| s.replace("e\u{301}", "é"));
        assert_eq!((e.text.as_str(), e.caret), ("é!", "é".len()));
    }
}
