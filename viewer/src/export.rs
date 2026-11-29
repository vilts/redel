//! Exports: CSV tables, a text listing and a PDF of the ladder.

use std::fmt::Write as _;

use fanuc_pmc::ladder::{RB2_TABLES, format_param, mnemonic};
use redel_core::layout::{CellKind, FUNCTION_LINES_PER_ROW};
use redel_core::{Diagram, Op, Param, Rung, UseKind, XrefKey};

use crate::document::Document;
use crate::pdf::{self, Align, Font, Pdf};
use crate::xref_view::key_text;

/// One export the user can pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Export {
    LadderPdf,
    ListingText,
    SymbolsCsv,
    CrossReferenceCsv,
    AlarmsCsv,
}

impl Export {
    pub const ALL: [Export; 5] = [
        Export::LadderPdf,
        Export::ListingText,
        Export::SymbolsCsv,
        Export::CrossReferenceCsv,
        Export::AlarmsCsv,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Export::LadderPdf => "Ladder diagram (PDF)",
            Export::ListingText => "Mnemonic listing (text)",
            Export::SymbolsCsv => "Symbols (CSV)",
            Export::CrossReferenceCsv => "Cross-reference (CSV)",
            Export::AlarmsCsv => "Alarm messages (CSV)",
        }
    }

    /// Suggested file name, from the ROM file's name.
    pub fn file_name(self, rom_name: &str) -> String {
        let stem = rom_name.rsplit_once('.').map_or(rom_name, |(s, _)| s);
        let suffix = match self {
            Export::LadderPdf => "ladder.pdf",
            Export::ListingText => "listing.txt",
            Export::SymbolsCsv => "symbols.csv",
            Export::CrossReferenceCsv => "xref.csv",
            Export::AlarmsCsv => "alarms.csv",
        };
        format!("{stem}_{suffix}")
    }

    pub fn render(self, doc: &Document) -> Vec<u8> {
        match self {
            Export::LadderPdf => ladder_pdf(doc),
            Export::ListingText => listing_text(doc).into_bytes(),
            Export::SymbolsCsv => symbols_csv(doc).into_bytes(),
            Export::CrossReferenceCsv => xref_csv(doc).into_bytes(),
            Export::AlarmsCsv => alarms_csv(doc).into_bytes(),
        }
    }
}

/// One CSV field, quoted when needed (RFC 4180).
fn field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn row(out: &mut String, fields: &[&str]) {
    let line: Vec<String> = fields.iter().map(|f| field(f)).collect();
    out.push_str(&line.join(","));
    out.push_str("\r\n");
}

pub fn symbols_csv(doc: &Document) -> String {
    let mut out = String::new();
    row(&mut out, &["address", "symbol", "comment", "uses"]);
    for s in &doc.rom.program.symbols {
        let uses = doc.xref.uses_of(s.address).len().to_string();
        row(
            &mut out,
            &[&s.address.to_string(), &s.name, &s.comment, &uses],
        );
    }
    out
}

/// One row per use.
pub fn xref_csv(doc: &Document) -> String {
    let mut out = String::new();
    row(
        &mut out,
        &["address", "symbol", "comment", "net", "step", "use"],
    );
    for (key, uses) in &doc.xref.entries {
        let sym = match key {
            XrefKey::Address(a) => doc.symbol(*a),
            XrefKey::Numbered { .. } => None,
        };
        let (name, comment) = sym.map_or(("", ""), |s| (s.name.as_str(), s.comment.as_str()));
        for u in uses {
            let kind = match &u.kind {
                UseKind::Contact { negated: false } => "contact".to_string(),
                UseKind::Contact { negated: true } => "contact inverted".to_string(),
                UseKind::Coil => "coil".to_string(),
                UseKind::Function {
                    number,
                    name,
                    index,
                } => match index {
                    Some(i) => format!("SUB{number} {name} parameter {}", i + 1),
                    None => format!("SUB{number} {name}"),
                },
            };
            row(
                &mut out,
                &[
                    &key_text(key),
                    name,
                    comment,
                    &u.net.to_string(),
                    &u.step.to_string(),
                    &kind,
                ],
            );
        }
    }
    out
}

pub fn alarms_csv(doc: &Document) -> String {
    let mut out = String::new();
    row(&mut out, &["bit", "symbol", "message", "uses"]);
    for m in &doc.rom.program.messages {
        let name = doc.symbol(m.address).map_or("", |s| s.name.as_str());
        let uses = doc.xref.uses_of(m.address).len().to_string();
        row(&mut out, &[&m.address.to_string(), name, &m.text, &uses]);
    }
    out
}

/// Title block, then every net as `step  instruction  symbol  comment`.
pub fn listing_text(doc: &Document) -> String {
    let p = &doc.rom.program;
    let mut out = String::new();
    let _ = writeln!(out, "{}  ({})", doc.file_name, doc.rom.pmc_type());
    for f in &p.info {
        let _ = writeln!(out, "{:<24}{}", f.label, f.value);
    }
    let _ = writeln!(
        out,
        "Contents: {} nets, {} steps, {} symbols, {} alarm messages",
        p.nets.len(),
        p.steps(),
        p.symbols.len(),
        p.messages.len()
    );
    for net in &p.nets {
        let _ = writeln!(out, "\nN{:05}", net.number);
        for ins in &net.instructions {
            let text = mnemonic(&ins.op, &RB2_TABLES);
            let operand = match &ins.op {
                Op::Load(b) | Op::LoadPush(b) | Op::And(b) | Op::Or(b) | Op::Out(b) => {
                    Some(b.address)
                }
                _ => None,
            };
            let sym = operand.and_then(|a| doc.symbol(a));
            let (name, comment) = sym.map_or(("", ""), |s| (s.name.as_str(), s.comment.as_str()));
            let line = format!("{:>6}  {:<40}{:<8}{}", ins.step, text, name, comment);
            let _ = writeln!(out, "{}", line.trim_end());
        }
    }
    out
}

// PDF layout, in points.
const MARGIN: f32 = 36.0;
const CELL_W: f32 = 42.0;
const CELL_H: f32 = 28.0;
const NET_HEADING: f32 = 13.0;
const NET_GAP: f32 = 9.0;
const COMMENT_W: f32 = 150.0;
const SMALL: f32 = 5.8;
const PAGE_TOP: f32 = MARGIN + 22.0;

/// The ladder, net by net on A4 pages, after a title page.
pub fn ladder_pdf(doc: &Document) -> Vec<u8> {
    let mut pdf = Pdf::new();
    title_page(&mut pdf, doc);

    let usable_w = pdf::PAGE_WIDTH - 2.0 * MARGIN;
    let bottom = pdf::PAGE_HEIGHT - MARGIN;
    let mut y = f32::INFINITY;
    for net in &doc.rom.program.nets {
        let diagram = Rung::from_net(net).map(|r| Diagram::new(&r));
        let (cols, rows) = diagram.as_ref().map_or((1, 1), |d| (d.cols, d.rows));
        // Narrow wide nets so the rail and comments still fit the page.
        let scale = (usable_w / (f32::from(cols) * CELL_W + COMMENT_W)).min(1.0);
        let height = NET_HEADING + f32::from(rows) * CELL_H * scale + NET_GAP;
        if y + height > bottom {
            new_ladder_page(&mut pdf, doc);
            y = PAGE_TOP;
        }
        pdf.text(
            MARGIN,
            y,
            7.0,
            Font::Bold,
            Align::Left,
            &format!("N{:05}  step {}", net.number, net.first_step().unwrap_or(0)),
        );
        match &diagram {
            Ok(d) => draw_diagram(&mut pdf, doc, d, MARGIN, y + NET_HEADING, scale),
            Err(e) => pdf.text(
                MARGIN,
                y + NET_HEADING,
                SMALL,
                Font::Regular,
                Align::Left,
                &format!("cannot draw this net ({e})"),
            ),
        }
        y += height;
    }
    pdf.finish(&format!("{} ladder", doc.file_name))
}

fn title_page(pdf: &mut Pdf, doc: &Document) {
    pdf.new_page();
    let p = &doc.rom.program;
    let mut y = MARGIN + 40.0;
    pdf.text(MARGIN, y, 16.0, Font::Bold, Align::Left, &doc.file_name);
    y += 26.0;
    pdf.text(
        MARGIN,
        y,
        9.0,
        Font::Regular,
        Align::Left,
        doc.rom.pmc_type(),
    );
    y += 24.0;
    for f in &p.info {
        pdf.text(MARGIN, y, 9.0, Font::Bold, Align::Left, &f.label);
        pdf.text(MARGIN + 170.0, y, 9.0, Font::Regular, Align::Left, &f.value);
        y += 14.0;
    }
    y += 10.0;
    let counts = format!(
        "{} nets, {} steps, {} symbols, {} alarm messages",
        p.nets.len(),
        p.steps(),
        p.symbols.len(),
        p.messages.len()
    );
    pdf.text(MARGIN, y, 9.0, Font::Regular, Align::Left, &counts);
}

fn new_ladder_page(pdf: &mut Pdf, doc: &Document) {
    pdf.new_page();
    let page = pdf.page_count();
    pdf.text(
        MARGIN,
        MARGIN,
        7.0,
        Font::Regular,
        Align::Left,
        &doc.file_name,
    );
    pdf.text(
        pdf::PAGE_WIDTH - MARGIN - 40.0,
        MARGIN,
        7.0,
        Font::Regular,
        Align::Left,
        &format!("page {page}"),
    );
    pdf.line(
        MARGIN,
        MARGIN + 11.0,
        pdf::PAGE_WIDTH - MARGIN,
        MARGIN + 11.0,
        0.3,
    );
}

/// Draw one diagram with its top-left grid corner at (x0, y0).
fn draw_diagram(pdf: &mut Pdf, doc: &Document, d: &Diagram, x0: f32, y0: f32, scale: f32) {
    let (cw, ch) = (CELL_W * scale, CELL_H * scale);
    let size = SMALL * scale.max(0.85);
    let line = 0.6;
    let x = |col: u16| x0 + f32::from(col) * cw;
    let mid = |row: u16| y0 + (f32::from(row) + 0.5) * ch;
    let height = f32::from(d.rows) * ch;
    let right = x(d.cols);

    pdf.line(x0, y0, x0, y0 + height, 1.4);
    pdf.line(right, y0, right, y0 + height, 1.4);

    for cell in &d.cells {
        let (l, r, top, y) = (
            x(cell.col),
            x(cell.col + 1),
            y0 + f32::from(cell.row) * ch,
            mid(cell.row),
        );
        let c = (l + r) / 2.0;
        let half = 4.0 * scale;
        match cell.kind {
            CellKind::Wire => pdf.line(l, y, r, y, line),
            CellKind::Contact(b) | CellKind::Coil(b) => {
                pdf.line(l, y, c - half, y, line);
                pdf.line(c + half, y, r, y, line);
                if matches!(cell.kind, CellKind::Coil(_)) {
                    pdf.circle(c, y, half + 0.5, line);
                    if let Some(s) = doc.symbol(b.address).filter(|s| !s.comment.is_empty()) {
                        pdf.text(
                            right + 5.0,
                            y - size / 2.0,
                            size,
                            Font::Regular,
                            Align::Left,
                            &s.comment,
                        );
                    }
                } else {
                    pdf.line(c - half, y - 5.0 * scale, c - half, y + 5.0 * scale, line);
                    pdf.line(c + half, y - 5.0 * scale, c + half, y + 5.0 * scale, line);
                }
                if b.negated {
                    pdf.line(
                        c - half - 1.0,
                        y + 4.5 * scale,
                        c + half + 1.0,
                        y - 4.5 * scale,
                        line,
                    );
                }
                if let Some(s) = doc.symbol(b.address) {
                    pdf.text(c, top + 1.0, size, Font::Bold, Align::Center, &s.name);
                }
                pdf.text(
                    c,
                    top + ch - size - 1.0,
                    size,
                    Font::Regular,
                    Align::Center,
                    &b.address.to_string(),
                );
            }
        }
    }

    for link in &d.links {
        let lx = x(link.col);
        pdf.line(lx, mid(link.top), lx, mid(link.bottom), line);
    }

    if let Some(f) = &d.function {
        let (l, r) = (x(f.col) + 6.0 * scale, x(f.col + f.cols) - 6.0 * scale);
        let (top, bot) = (
            y0 + f32::from(f.row) * ch + 3.0,
            y0 + f32::from(f.row + f.rows) * ch - 3.0,
        );
        pdf.rect(l, top, r - l, bot - top, line);
        for &row in &f.input_rows {
            pdf.line(x(f.col), mid(row), l, mid(row), line);
        }
        pdf.line(r, mid(f.row), x(f.col + f.cols), mid(f.row), line);
        let mut lines = vec![(format!("SUB{} {}", f.call.number, f.call.name), Font::Bold)];
        for p in &f.call.params {
            let mut text = format_param(p);
            if let Param::Address(a) = p {
                if let Some(s) = doc.symbol(*a) {
                    text = format!("{text} {}", s.name);
                }
            }
            lines.push((text, Font::Regular));
        }
        // Spread the lines over the box, but never past its bottom.
        let fit = (bot - top - 4.0 - size) / (lines.len().max(2) - 1) as f32;
        let line_h = fit.min(ch / FUNCTION_LINES_PER_ROW as f32);
        for (i, (text, font)) in lines.iter().enumerate() {
            pdf.text(
                l + 3.0,
                top + 2.0 + i as f32 * line_h,
                size,
                *font,
                Align::Left,
                text,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Option<Document> {
        let bytes = test_support::read_private("STAR.ROM")?;
        Some(Document::load("STAR.ROM".into(), &bytes).unwrap())
    }

    #[test]
    fn csv_quoting() {
        assert_eq!(field("plain"), "plain");
        assert_eq!(field("a,b"), "\"a,b\"");
        assert_eq!(field("say \"hi\""), "\"say \"\"hi\"\"\"");
    }

    #[test]
    fn file_names() {
        assert_eq!(Export::SymbolsCsv.file_name("STAR.ROM"), "STAR_symbols.csv");
        assert_eq!(Export::LadderPdf.file_name("dump"), "dump_ladder.pdf");
    }

    #[test]
    fn csv_row_counts_match_the_program() {
        let Some(doc) = doc() else { return };
        let lines = |s: String| s.lines().count();
        assert_eq!(lines(symbols_csv(&doc)), 1 + 1168);
        assert_eq!(lines(alarms_csv(&doc)), 1 + 42);
        let uses: usize = doc.xref.entries.values().map(Vec::len).sum();
        assert_eq!(lines(xref_csv(&doc)), 1 + uses);
    }

    #[test]
    fn listing_has_every_instruction() {
        let Some(doc) = doc() else { return };
        let text = listing_text(&doc);
        let instructions: usize = doc
            .rom
            .program
            .nets
            .iter()
            .map(|n| n.instructions.len())
            .sum();
        let step_lines = text
            .lines()
            .filter(|l| {
                l.trim_start()
                    .split(' ')
                    .next()
                    .is_some_and(|w| w.parse::<u32>().is_ok())
            })
            .count();
        assert_eq!(step_lines, instructions);
        assert!(text.contains("\nN00564\n"));
    }

    #[test]
    fn ladder_pdf_is_well_formed() {
        let Some(doc) = doc() else { return };
        let bytes = ladder_pdf(&doc);
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
    }
}

/// Write every export of the private ROM into `$REDEL_EXPORT_DIR`, for
/// looking at them: `REDEL_EXPORT_DIR=out cargo test -p redel-viewer -- --ignored`.
#[cfg(test)]
#[test]
#[ignore = "writes files; run on demand"]
fn write_exports_for_inspection() {
    let Some(dir) = std::env::var_os("REDEL_EXPORT_DIR") else {
        return;
    };
    let Some(bytes) = test_support::read_private("STAR.ROM") else {
        return;
    };
    let doc = Document::load("STAR.ROM".into(), &bytes).unwrap();
    for e in Export::ALL {
        let path = std::path::Path::new(&dir).join(e.file_name(&doc.file_name));
        std::fs::write(path, e.render(&doc)).unwrap();
    }
}
