//! A minimal PDF writer: pages of one size with lines, circles, rectangles and
//! text in the standard Courier fonts (not embedded, ASCII/Latin-1 only).
//!
//! Coordinates are in points from the top-left corner of the page.

use std::fmt::Write as _;

/// A4 in points (210 × 297 mm): the short and the long side.
pub const A4_SHORT: f32 = 595.28;
pub const A4_LONG: f32 = 841.89;

/// Width of one Courier character as a fraction of the font size.
pub const COURIER_ADVANCE: f32 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Regular,
    Bold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
}

/// A document being built, one content stream per page.
pub struct Pdf {
    pages: Vec<String>,
    width: f32,
    height: f32,
}

impl Pdf {
    /// A document whose pages are `width` × `height` points.
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            pages: Vec::new(),
            width,
            height,
        }
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    pub fn new_page(&mut self) {
        self.pages.push(String::new());
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    fn out(&mut self) -> &mut String {
        if self.pages.is_empty() {
            self.new_page();
        }
        self.pages.last_mut().expect("a page exists")
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32) {
        let (y1, y2) = (self.height - y1, self.height - y2);
        let _ = writeln!(
            self.out(),
            "{width:.2} w {x1:.2} {y1:.2} m {x2:.2} {y2:.2} l S"
        );
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, width: f32) {
        let y = self.height - y - h;
        let _ = writeln!(self.out(), "{width:.2} w {x:.2} {y:.2} {w:.2} {h:.2} re S");
    }

    /// Circle outline, from four Bézier quarter arcs.
    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, width: f32) {
        const K: f32 = 0.552_284_8;
        let cy = self.height - cy;
        let k = K * r;
        let _ = writeln!(
            self.out(),
            "{width:.2} w {x0:.2} {cy:.2} m \
             {x0:.2} {a:.2} {b:.2} {top:.2} {cx:.2} {top:.2} c \
             {c:.2} {top:.2} {x1:.2} {a:.2} {x1:.2} {cy:.2} c \
             {x1:.2} {d:.2} {c:.2} {bot:.2} {cx:.2} {bot:.2} c \
             {b:.2} {bot:.2} {x0:.2} {d:.2} {x0:.2} {cy:.2} c S",
            x0 = cx - r,
            x1 = cx + r,
            top = cy + r,
            bot = cy - r,
            a = cy + k,
            d = cy - k,
            b = cx - k,
            c = cx + k,
        );
    }

    /// Text with its top edge at `y`. Characters outside Latin-1 print as `?`.
    pub fn text(&mut self, x: f32, y: f32, size: f32, font: Font, align: Align, text: &str) {
        let x = match align {
            Align::Left => x,
            Align::Center => x - text_width(text, size) / 2.0,
        };
        let baseline = self.height - y - size * 0.8;
        let f = match font {
            Font::Regular => "F1",
            Font::Bold => "F2",
        };
        let _ = writeln!(
            self.out(),
            "BT /{f} {size:.2} Tf {x:.2} {baseline:.2} Td ({}) Tj ET",
            escape(text)
        );
    }

    /// Serialise the document.
    pub fn finish(self, title: &str) -> Vec<u8> {
        let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets: Vec<usize> = Vec::new();
        let mut obj = |out: &mut Vec<u8>, body: &[u8]| {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        };

        let (width, height) = (self.width, self.height);
        let pages = if self.pages.is_empty() {
            vec![String::new()]
        } else {
            self.pages
        };
        // Objects: 1 catalog, 2 page tree, 3-4 fonts, 5 info, then per page
        // a page object and its content stream.
        let first_page = 6;
        let kids: String = (0..pages.len())
            .map(|i| format!("{} 0 R", first_page + 2 * i))
            .collect::<Vec<_>>()
            .join(" ");
        obj(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
        obj(
            &mut out,
            format!("<< /Type /Pages /Count {} /Kids [{kids}] >>", pages.len()).as_bytes(),
        );
        obj(
            &mut out,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>",
        );
        obj(
            &mut out,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier-Bold /Encoding /WinAnsiEncoding >>",
        );
        obj(
            &mut out,
            format!("<< /Title ({}) /Producer (redel) >>", escape(title)).as_bytes(),
        );
        for (i, content) in pages.iter().enumerate() {
            let contents = first_page + 2 * i + 1;
            obj(
                &mut out,
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] \
                     /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {contents} 0 R >>"
                )
                .as_bytes(),
            );
            let bytes = latin1(content);
            let mut stream = format!("<< /Length {} >>\nstream\n", bytes.len()).into_bytes();
            stream.extend_from_slice(&bytes);
            stream.extend_from_slice(b"\nendstream");
            obj(&mut out, &stream);
        }

        let xref = out.len();
        out.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes(),
        );
        for o in &offsets {
            out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                offsets.len() + 1
            )
            .as_bytes(),
        );
        out
    }
}

/// Width of `text` in Courier at `size` points.
pub fn text_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * COURIER_ADVANCE
}

/// Escape a PDF string literal; non-Latin-1 characters become `?`.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 => out.push(' '),
            c if (c as u32) <= 0xFF => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

/// Content streams are written as Latin-1 bytes.
fn latin1(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| u8::try_from(c as u32).unwrap_or(b'?'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_strings() {
        assert_eq!(escape(r"a(b)c\d"), r"a\(b\)c\\d");
        assert_eq!(escape("x\u{2603}y"), "x?y");
    }

    #[test]
    fn cross_reference_offsets_point_at_objects() {
        let mut pdf = Pdf::new(A4_SHORT, A4_LONG);
        pdf.text(10.0, 10.0, 9.0, Font::Bold, Align::Left, "Hello (world)");
        pdf.new_page();
        pdf.line(0.0, 0.0, 100.0, 100.0, 1.0);
        pdf.circle(50.0, 50.0, 5.0, 1.0);
        let bytes = pdf.finish("test");
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.trim_end().ends_with("%%EOF"));
        assert!(text.contains("/Count 2"));

        // startxref points at the xref table, and every entry at its object.
        let startxref: usize = text
            .rsplit("startxref\n")
            .next()
            .and_then(|t| t.lines().next())
            .and_then(|n| n.parse().ok())
            .unwrap();
        assert!(bytes[startxref..].starts_with(b"xref"));
        let table = &text[startxref..];
        for (n, line) in table
            .lines()
            .skip(3)
            .take_while(|l| l.ends_with(" n "))
            .enumerate()
        {
            let off: usize = line[..10].parse().unwrap();
            let expect = format!("{} 0 obj", n + 1);
            assert!(
                bytes[off..].starts_with(expect.as_bytes()),
                "object {}",
                n + 1
            );
        }
    }
}
