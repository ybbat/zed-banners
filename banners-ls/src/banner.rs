// note this is standard widths, may be slightly off depending on how application draws glyphs
use unicode_width::UnicodeWidthChar;

pub fn pad_line(
    line: &str,
    width: usize,
    tab_width: usize,
    fill_chars: &[char],
    markers: &[&'static str],
) -> Option<String> {
    let banner = Banner::parse(line, markers, fill_chars)?;
    if !line.trim_end().ends_with(banner.fill_char) {
        return None;
    }
    let padded = banner.render(width, tab_width)?;
    (padded != line).then_some(padded) // None if unchanged
}

// returns (line number, original line, padded line) for each changed line
pub fn pad_lines<'a>(
    text: &'a str,
    lines: std::ops::Range<usize>,
    width: usize,
    tab_width: usize,
    fill_chars: &[char],
    markers: &[&'static str],
) -> impl Iterator<Item = (usize, &'a str, String)> {
    text.lines()
        .enumerate()
        .skip(lines.start)
        .take(lines.len())
        .filter_map(move |(n, line)| {
            Some((
                n,
                line,
                pad_line(line, width, tab_width, fill_chars, markers)?,
            ))
        })
}

// {indent}{marker}
#[derive(Clone, Copy)]
pub struct Comment<'a> {
    pub indent: &'a str,
    pub marker: &'a str,
}

impl<'a> Comment<'a> {
    // valid_markers is the valid line comment identifiers for the language
    pub fn parse(line: &'a str, valid_markers: &[&'static str]) -> Option<(Self, &'a str)> {
        let body = line.trim_start_matches([' ', '\t']);
        let indent = &line[..line.len() - body.len()];
        let marker = valid_markers
            .iter()
            .copied()
            .filter(|m| body.starts_with(m))
            .max_by_key(|m| m.len())?;
        Some((Comment { indent, marker }, &body[marker.len()..]))
    }
}

impl std::fmt::Display for Comment<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.indent, self.marker)
    }
}

// {comment}{space}{c}{c} {title} {c}... until width
#[derive(Clone, Copy)]
pub struct Banner<'a> {
    pub comment: Comment<'a>,
    pub space: &'a str,
    pub fill_char: char,
    pub title: Option<&'a str>,
}

impl<'a> Banner<'a> {
    pub fn parse(
        line: &'a str,
        valid_markers: &[&'static str],
        fill_chars: &[char],
    ) -> Option<Self> {
        let (comment, text) = Comment::parse(line, valid_markers)?;
        Self::from_comment(comment, text, fill_chars)
    }

    pub fn from_comment(comment: Comment<'a>, text: &'a str, fill_chars: &[char]) -> Option<Self> {
        let text = text.trim_end();

        let (space, text) = match text.strip_prefix(' ') {
            Some(rest) => (" ", rest),
            None => ("", text),
        };

        let fill_char = text.chars().next().filter(|c| fill_chars.contains(c))?;
        let title = text
            .strip_prefix(fill_char)?
            .strip_prefix(fill_char)?
            .trim_matches(fill_char)
            .trim();

        Some(Banner {
            comment,
            space,
            fill_char,
            title: (!title.is_empty()).then_some(title),
        })
    }

    pub fn before_title(&self) -> String {
        format!(
            "{}{}{}{} ",
            self.comment, self.space, self.fill_char, self.fill_char
        )
    }

    pub fn before_fill(&self) -> String {
        if let Some(title) = &self.title {
            format!("{}{} ", self.before_title(), title) // "// -- title ----"
        } else {
            format!("{}{}", self.comment, self.space) // "// ----------"
        }
    }

    pub fn fill(&self, width: usize, tab_width: usize) -> Option<String> {
        // if char has 0 width we can't fill with it for obvious reasons
        let char_width = self.fill_char.width().filter(|&w| w > 0)?;

        let amount = width
            .checked_sub(row_length(&self.before_fill(), tab_width))
            .map(|cols| cols / char_width)
            .filter(|&n| n >= 2)?;

        Some(std::iter::repeat_n(self.fill_char, amount).collect())
    }

    pub fn render(&self, width: usize, tab_width: usize) -> Option<String> {
        Some(self.before_fill() + &self.fill(width, tab_width)?)
    }
}

fn row_length(s: &str, tab_width: usize) -> usize {
    s.chars().fold(0, |col, c| {
        if c == '\t' {
            col + tab_width - col % tab_width
        } else {
            col + c.width().unwrap_or(0)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const M: &[&str] = &["//", "///"]; // markers
    const F: &[char] = &['-', '=']; // fill chars
    fn p(s: &str, w: usize) -> Option<String> {
        pad_line(s, w, 4, F, M)
    }

    #[test]
    fn titled() {
        assert_eq!(
            p("// -- title --", 30).unwrap(),
            "// -- title ------------------"
        );
    }

    #[test]
    fn blank() {
        assert_eq!(p("// --", 30).unwrap(), "// ---------------------------");
    }

    #[test]
    fn alts() {
        assert_eq!(p("/// ==", 30).unwrap(), "/// ==========================");
    }

    #[test]
    fn space_indents() {
        assert_eq!(
            p("    // -- title --", 30).unwrap(),
            "    // -- title --------------"
        );
    }

    #[test]
    fn tab_indents() {
        assert_eq!(
            p("\t// -- title --", 30).unwrap(),
            "\t// -- title --------------"
        );
    }

    #[test]
    fn no_space() {
        assert_eq!(
            p("//-- title --", 30).unwrap(),
            "//-- title -------------------"
        );
    }

    #[test]
    fn too_long() {
        assert_eq!(p("// -- a title which is a bit too long", 10), None);
    }

    #[test]
    fn not_banner() {
        assert_eq!(p("// comment", 30), None);
        assert_eq!(p("int x = y;", 30), None);
        assert_eq!(p("// int x = y", 30), None);
        assert_eq!(p("// a == b", 30), None);
    }
}
