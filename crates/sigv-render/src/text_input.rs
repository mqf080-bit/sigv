//! Pure-logic single-line text input state machine with Grapheme-safe UTF-8 editing and
//! `zwp_text_input_v3` double-buffered IME preedit/commit support (Fcitx5 / IBus).

use unicode_segmentation::UnicodeSegmentation;

/// Uncommitted IME composition string (e.g. Pinyin preedit) kept strictly separate from `text`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PreeditState {
    pub text: String,
    pub cursor_begin: usize,
    pub cursor_end: usize,
}

/// Pending `zwp_text_input_v3` double-buffered events applied atomically on `done(serial)`.
#[derive(Debug, Clone, Default)]
pub struct PendingImeUpdate {
    pub preedit: Option<PreeditState>,
    pub preedit_updated: bool,
    pub commit: Option<String>,
    pub delete_before: u32,
    pub delete_after: u32,
}

/// Single-line UTF-8 text input state (zero Wayland/GPU dependency, 100% unit-testable).
#[derive(Debug, Clone, Default)]
pub struct TextInputState {
    text: String,
    /// Byte offset strictly aligned to a UTF-8 grapheme cluster boundary.
    cursor: usize,
    preedit: Option<PreeditState>,
}

impl TextInputState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Committed text excluding any active IME preedit string.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor_byte(&self) -> usize {
        self.cursor
    }

    pub fn preedit(&self) -> Option<&PreeditState> {
        self.preedit.as_ref().filter(|p| !p.text.is_empty())
    }

    pub fn has_active_preedit(&self) -> bool {
        self.preedit().is_some()
    }

    /// Return `(before_cursor, active_preedit, after_cursor)` slices for rendering.
    pub fn display_parts(&self) -> (&str, Option<&str>, &str) {
        let before = &self.text[..self.cursor];
        let after = &self.text[self.cursor..];
        let pre = self.preedit().map(|p| p.text.as_str());
        (before, pre, after)
    }

    /// Combined logical display string (`before + preedit + after`).
    pub fn display_string(&self) -> String {
        let (before, pre, after) = self.display_parts();
        let mut out = String::with_capacity(self.text.len() + pre.map_or(0, str::len));
        out.push_str(before);
        if let Some(p) = pre {
            out.push_str(p);
        }
        out.push_str(after);
        out
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.preedit = None;
    }

    pub fn set_text(&mut self, value: &str) {
        self.text = sanitize_single_line(value);
        self.cursor = self.text.len();
        self.preedit = None;
    }

    /// Insert sanitized single-line UTF-8 text at the current grapheme-aligned cursor.
    pub fn insert_text(&mut self, input: &str) {
        let clean = sanitize_single_line(input);
        if clean.is_empty() {
            return;
        }
        self.text.insert_str(self.cursor, &clean);
        self.cursor += clean.len();
    }

    /// Delete one grapheme cluster immediately before the cursor (never panics on CJK/Emoji).
    pub fn backspace(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        let prev = prev_grapheme_boundary(&self.text, self.cursor);
        self.text.drain(prev..self.cursor);
        self.cursor = prev;
        true
    }

    /// Delete one grapheme cluster immediately after the cursor.
    pub fn delete_forward(&mut self) -> bool {
        if self.cursor >= self.text.len() {
            return false;
        }
        let next = next_grapheme_boundary(&self.text, self.cursor);
        self.text.drain(self.cursor..next);
        true
    }

    /// Delete backward to the previous whitespace/word boundary (`Ctrl+W` / `Ctrl+Backspace`).
    pub fn delete_word_backward(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        let mut pos = self.cursor;
        // Skip trailing whitespace first
        while pos > 0 {
            let prev = prev_grapheme_boundary(&self.text, pos);
            if self.text[prev..pos].chars().all(char::is_whitespace) {
                pos = prev;
            } else {
                break;
            }
        }
        // Delete non-whitespace word
        while pos > 0 {
            let prev = prev_grapheme_boundary(&self.text, pos);
            if !self.text[prev..pos].chars().all(char::is_whitespace) {
                pos = prev;
            } else {
                break;
            }
        }
        self.text.drain(pos..self.cursor);
        self.cursor = pos;
        true
    }

    /// Clear from start of line to cursor (`Ctrl+U`).
    pub fn clear_to_start(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        self.text.drain(0..self.cursor);
        self.cursor = 0;
        true
    }

    pub fn move_left(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        self.cursor = prev_grapheme_boundary(&self.text, self.cursor);
        true
    }

    pub fn move_right(&mut self) -> bool {
        if self.cursor >= self.text.len() {
            return false;
        }
        self.cursor = next_grapheme_boundary(&self.text, self.cursor);
        true
    }

    pub fn move_home(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        self.cursor = 0;
        true
    }

    pub fn move_end(&mut self) -> bool {
        if self.cursor == self.text.len() {
            return false;
        }
        self.cursor = self.text.len();
        true
    }

    /// Atomically apply buffered `zwp_text_input_v3` events upon receiving `done(serial)`.
    /// Protocol-mandated order: clear previous preedit -> delete_surrounding -> commit -> new preedit.
    pub fn apply_ime_done(&mut self, pending: PendingImeUpdate) -> bool {
        let mut changed = false;

        // 1. Clear old preedit
        if self.preedit.take().is_some() {
            changed = true;
        }

        // 2. Delete surrounding bytes clamped cleanly to char boundaries
        if pending.delete_before > 0 || pending.delete_after > 0 {
            let start = floor_char_boundary(
                &self.text,
                self.cursor.saturating_sub(pending.delete_before as usize),
            );
            let end = ceil_char_boundary(
                &self.text,
                self.cursor
                    .saturating_add(pending.delete_after as usize)
                    .min(self.text.len()),
            );
            if start < end {
                self.text.drain(start..end);
                self.cursor = start;
                changed = true;
            }
        }

        // 3. Commit string
        if let Some(commit) = pending.commit
            && !commit.is_empty()
        {
            self.insert_text(&commit);
            changed = true;
        }

        // 4. Attach new preedit string
        if pending.preedit_updated
            && let Some(pre) = pending.preedit
            && !pre.text.is_empty()
        {
            self.preedit = Some(pre);
            changed = true;
        }

        changed
    }
}

fn sanitize_single_line(raw: &str) -> String {
    raw.replace(['\r', '\n', '\t'], " ")
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

fn prev_grapheme_boundary(s: &str, byte_idx: usize) -> usize {
    s[..byte_idx]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(idx, _)| idx)
}

fn next_grapheme_boundary(s: &str, byte_idx: usize) -> usize {
    s[byte_idx..]
        .graphemes(true)
        .next()
        .map_or(s.len(), |g| byte_idx + g.len())
}

fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn ceil_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cjk_and_emoji_editing_never_panics() {
        let mut st = TextInputState::new();
        st.insert_text("你好世界🚀");
        assert_eq!(st.text(), "你好世界🚀");
        st.backspace();
        assert_eq!(st.text(), "你好世界");
        st.move_left();
        st.insert_text("SIGV");
        assert_eq!(st.text(), "你好世SIGV界");
        st.delete_forward();
        assert_eq!(st.text(), "你好世SIGV");
    }

    #[test]
    fn ime_v3_done_sequence_handles_preedit_then_commit() {
        let mut st = TextInputState::new();
        st.insert_text("打开 ");

        // Step 1: Fcitx5 sends Pinyin preedit "wangyiyun"
        st.apply_ime_done(PendingImeUpdate {
            preedit: Some(PreeditState {
                text: "wangyiyun".into(),
                cursor_begin: 9,
                cursor_end: 9,
            }),
            preedit_updated: true,
            ..Default::default()
        });
        assert!(st.has_active_preedit());
        assert_eq!(st.text(), "打开 ");
        assert_eq!(st.display_string(), "打开 wangyiyun");

        // Step 2: User selects candidate -> Fcitx5 commits "网易云" and clears preedit
        st.apply_ime_done(PendingImeUpdate {
            preedit: None,
            preedit_updated: true,
            commit: Some("网易云".into()),
            ..Default::default()
        });
        assert!(!st.has_active_preedit());
        assert_eq!(st.text(), "打开 网易云");
        assert_eq!(st.display_string(), "打开 网易云");
    }
}
