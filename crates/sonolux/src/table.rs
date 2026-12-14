//! Minimal aligned text tables for terminal output.

use std::fmt::Write as _;

/// A table with a header row; columns are padded to their widest cell.
#[derive(Debug, Default)]
pub struct Table {
    header: Vec<String>,
    rows: Vec<Vec<String>>,
    max_width: Option<usize>,
}

/// Display width of a string, ignoring ANSI escape sequences. Counts chars,
/// which is right for the ASCII/Latin text and symbols we print.
pub fn display_width(s: &str) -> usize {
    let mut width = 0;
    let mut in_escape = false;
    for c in s.chars() {
        match (in_escape, c) {
            (false, '\x1b') => in_escape = true,
            (true, 'm') => in_escape = false,
            (true, _) => {}
            (false, _) => width += 1,
        }
    }
    width
}

/// `s` with control characters (terminal escape sequences, newlines, ...)
/// replaced by U+FFFD, for printing text that came from the daemon or from
/// files: a crafted instance or preset name must not drive the terminal.
pub fn printable(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { '\u{fffd}' } else { c }).collect()
}

/// Shorten `s` to `max` display columns with an ellipsis (plain text only).
pub fn truncate(s: &str, max: usize) -> String {
    if display_width(s) <= max || max == 0 {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

impl Table {
    /// A table with these column titles.
    pub fn new<I: IntoIterator<Item = S>, S: Into<String>>(header: I) -> Self {
        Self { header: header.into_iter().map(Into::into).collect(), rows: Vec::new(), max_width: None }
    }

    /// Limit the total line width by truncating the last column.
    pub fn max_width(mut self, width: usize) -> Self {
        self.max_width = Some(width);
        self
    }

    /// Append a row.
    pub fn row<I: IntoIterator<Item = S>, S: Into<String>>(&mut self, cells: I) {
        self.rows.push(cells.into_iter().map(Into::into).collect());
    }

    /// Render with two spaces between columns and no trailing spaces.
    pub fn render(&self) -> String {
        let cols = self.header.len();
        let mut widths: Vec<usize> = self.header.iter().map(|h| display_width(h)).collect();
        for row in &self.rows {
            for (i, cell) in row.iter().enumerate().take(cols) {
                widths[i] = widths[i].max(display_width(cell));
            }
        }
        let mut last_max = None;
        if let (Some(max), Some(last)) = (self.max_width, widths.last().copied()) {
            let before: usize = widths[..cols - 1].iter().map(|w| w + 2).sum();
            let room = max.saturating_sub(before).max(12);
            if last > room {
                last_max = Some(room);
                widths[cols - 1] = room;
            }
        }
        let mut out = String::new();
        let mut line = |cells: &[String]| {
            let mut text = String::new();
            for (i, w) in widths.iter().enumerate() {
                let cell = cells.get(i).map(String::as_str).unwrap_or("");
                let cell = if i == cols - 1 {
                    last_max.map_or(cell.to_owned(), |m| truncate(cell, m))
                } else {
                    cell.to_owned()
                };
                text.push_str(&cell);
                if i + 1 < cols {
                    text.push_str(&" ".repeat(w.saturating_sub(display_width(&cell)) + 2));
                }
            }
            let _ = writeln!(out, "{}", text.trim_end());
        };
        line(&self.header);
        for row in &self.rows {
            line(row);
        }
        out
    }
}

/// Terminal width from `$COLUMNS`, or a comfortable default.
pub fn terminal_width() -> usize {
    std::env::var("COLUMNS").ok().and_then(|c| c.parse().ok()).filter(|&c: &usize| c >= 40).unwrap_or(120)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_columns() {
        let mut t = Table::new(["ID", "NAME"]);
        t.row(["a", "Alpha"]);
        t.row(["longer", "B"]);
        assert_eq!(t.render(), "ID      NAME\na       Alpha\nlonger  B\n");
    }

    #[test]
    fn ignores_ansi_in_widths_and_truncates_last_column() {
        assert_eq!(display_width("\x1b[31mred\x1b[0m"), 3);
        let mut t = Table::new(["A", "DESCRIPTION"]).max_width(20);
        t.row(["x", "a very long description that will not fit"]);
        let out = t.render();
        assert!(out.lines().all(|l| display_width(l) <= 20), "{out}");
        assert!(out.contains('\u{2026}'));
    }
}
