//! Splitting a printout into titled pages.

use crate::text;

/// One printed page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// Section title, e.g. `SYMBOL & COMMENT`.
    pub title: String,
    /// Page number within the section.
    pub number: u32,
    /// 1-based line number of the title line.
    pub title_line: usize,
    /// Body lines after the title line, with their 1-based line numbers.
    /// The banner line that starts the next page (`[NAME]`) is not included.
    pub lines: Vec<(usize, String)>,
}

/// A whole printout, split into pages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Printout {
    /// Banner text from the page headers, e.g. `SHOP` for `[SHOP]`.
    pub banner: Option<String>,
    pub pages: Vec<Page>,
}

impl Printout {
    /// Clean raw printout bytes (see [`text::clean`]) and split them into pages.
    pub fn from_bytes(raw: &[u8]) -> Self {
        Self::from_text(&text::clean(raw))
    }

    /// Split already-clean text into pages.
    ///
    /// A page starts at a title line such as
    /// `***     SYMBOL & COMMENT     ****        PAGE   1`. Lines before the
    /// first title line are ignored, apart from the banner.
    pub fn from_text(text: &str) -> Self {
        let mut out = Printout::default();
        for (idx, line) in text.lines().enumerate() {
            let line_no = idx + 1;
            if let Some((title, number)) = parse_title(line) {
                if let Some(prev) = out.pages.last_mut() {
                    let banner = strip_trailing_banner(&mut prev.lines);
                    out.banner = out.banner.take().or(banner);
                }
                out.pages.push(Page {
                    title,
                    number,
                    title_line: line_no,
                    lines: Vec::new(),
                });
            } else if let Some(page) = out.pages.last_mut() {
                page.lines.push((line_no, line.trim_end().to_string()));
            } else if out.banner.is_none() {
                out.banner = parse_banner(line);
            }
        }
        if let Some(last) = out.pages.last_mut() {
            strip_trailing_banner(&mut last.lines);
        }
        out
    }

    /// Pages of one section, in order.
    pub fn section<'a>(&'a self, title: &'a str) -> impl Iterator<Item = &'a Page> + 'a {
        self.pages.iter().filter(move |p| p.title == title)
    }

    /// Distinct section titles in order of first appearance.
    pub fn section_titles(&self) -> Vec<&str> {
        let mut titles: Vec<&str> = Vec::new();
        for p in &self.pages {
            if !titles.contains(&p.title.as_str()) {
                titles.push(&p.title);
            }
        }
        titles
    }
}

/// `***  TITLE  ***   PAGE  n` → (`TITLE`, n). Title markers are runs of `*`.
fn parse_title(line: &str) -> Option<(String, u32)> {
    let rest = line.trim().strip_prefix("***")?;
    let (title, after) = rest.trim_start_matches('*').split_once("***")?;
    let number = after
        .trim_start_matches('*')
        .trim()
        .strip_prefix("PAGE")?
        .trim()
        .parse()
        .ok()?;
    let title = title.trim();
    (!title.is_empty()).then(|| (title.to_string(), number))
}

/// `[NAME]` → `NAME`.
fn parse_banner(line: &str) -> Option<String> {
    let inner = line.trim().strip_prefix('[')?.strip_suffix(']')?;
    Some(inner.to_string())
}

/// Remove trailing blank lines and a final `[NAME]` banner line; return the banner.
fn strip_trailing_banner(lines: &mut Vec<(usize, String)>) -> Option<String> {
    let pop_blanks = |lines: &mut Vec<(usize, String)>| {
        while lines.last().is_some_and(|(_, l)| l.trim().is_empty()) {
            lines.pop();
        }
    };
    pop_blanks(lines);
    let banner = lines.last().and_then(|(_, l)| parse_banner(l));
    if banner.is_some() {
        lines.pop();
        pop_blanks(lines);
    }
    banner
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
[SHOP]

              ***     TITLE DATA     ***                         PAGE   1
 1) NAME   TEST
[SHOP]

              ***     SYMBOL & COMMENT     ****                  PAGE   1
NO.    ADDRESS
0001   X0000.0      A
[SHOP]

              ***     SYMBOL & COMMENT     ****                  PAGE   2
0002   X0000.1      B
";

    #[test]
    fn splits_pages_and_drops_banners() {
        let p = Printout::from_text(SAMPLE);
        assert_eq!(p.banner.as_deref(), Some("SHOP"));
        assert_eq!(p.section_titles(), ["TITLE DATA", "SYMBOL & COMMENT"]);
        assert_eq!(p.pages.len(), 3);
        assert_eq!(p.pages[0].lines, [(4, " 1) NAME   TEST".to_string())]);
        assert_eq!(p.pages[1].number, 1);
        assert_eq!(p.pages[1].lines.len(), 2);
        assert_eq!(p.pages[2].number, 2);
        assert_eq!(p.pages[2].title_line, 12);
        assert_eq!(p.section("SYMBOL & COMMENT").count(), 2);
    }

    #[test]
    fn title_line_variants() {
        assert_eq!(
            parse_title("   ***     LADDER DIAGRAM     ***      PAGE  24"),
            Some(("LADDER DIAGRAM".into(), 24))
        );
        assert_eq!(parse_title("***  X  ****  PAGE 3"), Some(("X".into(), 3)));
        assert_eq!(parse_title("*---||---*"), None);
        assert_eq!(parse_title("***  X  ***"), None);
    }
}
