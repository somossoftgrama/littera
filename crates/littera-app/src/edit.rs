//! Single-line editor state used by the inline tab rename footer.
//!
//! The cursor is kept as a char index so editing stays UTF-8 safe and the
//! renderer can place the footer caret directly from it.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineEditor {
    pub text: String,
    /// Caret position counted in chars (0..=char_count).
    pub cursor: usize,
}

impl LineEditor {
    pub fn new(text: impl Into<String>) -> LineEditor {
        let text = text.into();
        let cursor = text.chars().count();
        LineEditor { text, cursor }
    }

    fn char_count(&self) -> usize {
        self.text.chars().count()
    }

    fn byte_at(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map(|(i, _)| i)
            .unwrap_or(self.text.len())
    }

    pub fn insert(&mut self, c: char) {
        let at = self.byte_at(self.cursor);
        self.text.insert(at, c);
        self.cursor += 1;
    }

    pub fn insert_str(&mut self, s: &str) {
        for c in s.chars() {
            if !c.is_control() {
                self.insert(c);
            }
        }
    }

    /// Delete the char before the caret. Returns true when something changed.
    pub fn backspace(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        let end = self.byte_at(self.cursor);
        let start = self.byte_at(self.cursor - 1);
        self.text.replace_range(start..end, "");
        self.cursor -= 1;
        true
    }

    /// Delete the char under the caret. Returns true when something changed.
    pub fn delete(&mut self) -> bool {
        if self.cursor >= self.char_count() {
            return false;
        }
        let start = self.byte_at(self.cursor);
        let end = self.byte_at(self.cursor + 1);
        self.text.replace_range(start..end, "");
        true
    }

    pub fn left(&mut self) -> bool {
        if self.cursor == 0 {
            false
        } else {
            self.cursor -= 1;
            true
        }
    }

    pub fn right(&mut self) -> bool {
        if self.cursor >= self.char_count() {
            false
        } else {
            self.cursor += 1;
            true
        }
    }

    pub fn home(&mut self) -> bool {
        let moved = self.cursor != 0;
        self.cursor = 0;
        moved
    }

    pub fn end(&mut self) -> bool {
        let end = self.char_count();
        let moved = self.cursor != end;
        self.cursor = end;
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_with_the_caret_at_the_end() {
        let ed = LineEditor::new("shell");
        assert_eq!(ed.text, "shell");
        assert_eq!(ed.cursor, 5);
    }

    #[test]
    fn insert_and_backspace_move_the_caret() {
        let mut ed = LineEditor::new("ab");
        ed.left();
        ed.insert('X');
        assert_eq!(ed.text, "aXb");
        assert_eq!(ed.cursor, 2);
        assert!(ed.backspace());
        assert_eq!(ed.text, "ab");
        assert_eq!(ed.cursor, 1);
        ed.home();
        assert!(!ed.backspace());
        assert_eq!(ed.text, "ab");
    }

    #[test]
    fn delete_home_end_and_arrows() {
        let mut ed = LineEditor::new("abc");
        ed.home();
        assert!(ed.delete());
        assert_eq!(ed.text, "bc");
        assert_eq!(ed.cursor, 0);
        assert!(ed.right());
        assert_eq!(ed.cursor, 1);
        assert!(ed.end());
        assert_eq!(ed.cursor, 2);
        assert!(!ed.right());
        assert!(!ed.delete());
        assert!(ed.left());
        assert_eq!(ed.cursor, 1);
    }

    #[test]
    fn multibyte_text_is_edited_by_chars() {
        let mut ed = LineEditor::new("ñandú");
        assert_eq!(ed.cursor, 5);
        assert!(ed.backspace());
        assert_eq!(ed.text, "ñand");
        assert_eq!(ed.cursor, 4);
        ed.home();
        assert!(ed.right());
        assert!(ed.delete());
        assert_eq!(ed.text, "ñnd");
        assert_eq!(ed.cursor, 1);
        ed.insert_str("e\u{0301}");
        assert_eq!(ed.text, "ñe\u{0301}nd");
    }
}
