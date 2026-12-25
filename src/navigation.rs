use serde::{Deserialize, Serialize};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Ltr,
    Rtl,
    Strip,
}

pub fn turn(page: usize, pages: usize, right: bool, mode: Mode) -> usize {
    if right != (mode == Mode::Rtl) {
        (page + 1).min(pages)
    } else {
        page.saturating_sub(1).max(1)
    }
}

// Keep the most recent unfinished chapter. After completion, advance then wrap.
pub fn resume(chapters: &[(i64, bool)]) -> Option<usize> {
    let latest = chapters
        .iter()
        .enumerate()
        .filter(|(_, c)| c.0 > 0)
        .max_by_key(|(_, c)| c.0)
        .map(|(i, _)| i)
        .unwrap_or(0);
    (latest..chapters.len())
        .chain(0..latest)
        .find(|&i| !chapters[i].1)
        .or_else(|| (!chapters.is_empty()).then_some(latest))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respect_reading_direction_and_chapter_limits() {
        assert_eq!(turn(1, 6, true, Mode::Rtl), 1);
        assert_eq!(turn(3, 6, false, Mode::Rtl), 4);
        assert_eq!(turn(3, 6, true, Mode::Ltr), 4);
        assert_eq!(turn(6, 6, true, Mode::Strip), 6);
    }

    #[test]
    fn resume_latest_or_advance_to_next_unread() {
        assert_eq!(resume(&[(0, false), (0, false)]), Some(0));
        assert_eq!(resume(&[(40, false), (30, false)]), Some(0));
        assert_eq!(resume(&[(40, true), (30, true), (0, false)]), Some(2));
        assert_eq!(resume(&[(0, false), (50, true)]), Some(0));
        assert_eq!(resume(&[(40, true), (30, true)]), Some(0));
        assert_eq!(resume(&[]), None);
    }
}
