//! Exports: CSV tables, a text listing and a PDF of the ladder.

use std::fmt::Write as _;

use fanuc_pmc::ladder::{format_param, mnemonic};
use redel_core::layout::{CellKind, FUNCTION_LINES_PER_ROW};
use redel_core::{CoilKind, Diagram, Op, Param, Rung, UseKind, XrefKey};

use crate::document::Document;
use crate::io_view::{io_rows, io_text};
use crate::pdf::{self, Align, Font, Pdf};
use crate::xref_view::key_text;
use fanuc_pmc::areas::Io;

/// One export the user can pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Export {
    LadderPdf,
    ListingText,
    SymbolsCsv,
    CrossReferenceCsv,
    AlarmsCsv,
    IoCsv,
    IoPdf,
}

impl Export {
    pub const ALL: [Export; 7] = [
        Export::LadderPdf,
        Export::ListingText,
        Export::SymbolsCsv,
        Export::CrossReferenceCsv,
        Export::AlarmsCsv,
        Export::IoCsv,
        Export::IoPdf,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Export::LadderPdf => "Ladder diagram (PDF)",
            Export::ListingText => "Mnemonic listing (text)",
            Export::SymbolsCsv => "Symbols (CSV)",
            Export::CrossReferenceCsv => "Cross-reference (CSV)",
            Export::AlarmsCsv => "Alarm messages (CSV)",
            Export::IoCsv => "I/O list (CSV)",
            Export::IoPdf => "I/O list (PDF, printable)",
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
            Export::IoCsv => "io.csv",
            Export::IoPdf => "io.pdf",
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
            Export::IoCsv => io_csv(doc).into_bytes(),
            Export::IoPdf => io_pdf(doc),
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

/// Net numbers as plain text: `1 4 12`.
fn net_list(nets: &[u32]) -> String {
    nets.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Inputs and outputs with symbol, comment and the nets using them.
pub fn io_csv(doc: &Document) -> String {
    let mut out = String::new();
    row(
        &mut out,
        &["address", "type", "symbol", "comment", "uses", "nets"],
    );
    for r in io_rows(doc) {
        row(
            &mut out,
            &[
                &r.address.to_string(),
                io_text(r.io),
                &r.name,
                &r.comment,
                &r.uses.to_string(),
                &net_list(&r.nets),
            ],
        );
    }
    out
}

/// Cut `text` to `chars` characters, marking the cut with `~`.
fn fit(text: &str, chars: usize) -> String {
    if text.chars().count() <= chars {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(chars.saturating_sub(1)).collect();
        s.push('~');
        s
    }
}

/// As many net numbers as fit in `chars` characters, then `+N` for the
/// ones left out.
fn fit_nets(nets: &[u32], chars: usize) -> String {
    let all = net_list(nets);
    if all.len() <= chars {
        return all;
    }
    let mut out = String::new();
    for (i, n) in nets.iter().enumerate() {
        let rest = format!(" +{}", nets.len() - i);
        let next = if out.is_empty() {
            n.to_string()
        } else {
            format!("{out} {n}")
        };
        if next.len() + format!(" +{}", nets.len() - i - 1).len() > chars {
            out.push_str(&rest);
            return out;
        }
        out = next;
    }
    out
}

/// The I/O list on portrait A4 pages, inputs first, for printing.
pub fn io_pdf(doc: &Document) -> Vec<u8> {
    const SIZE: f32 = 7.5;
    const ROW: f32 = 11.0;
    let mut pdf = Pdf::new(pdf::A4_SHORT, pdf::A4_LONG);
    let rows = io_rows(doc);
    let char_w = pdf::text_width("0", SIZE);
    // Column x positions and widths in characters.
    let cols: [(f32, &str, usize); 5] = [
        (MARGIN, "Address", 9),
        (MARGIN + 48.0, "Type", 6),
        (MARGIN + 84.0, "Symbol", 8),
        (MARGIN + 128.0, "Comment", 44),
        (MARGIN + 330.0, "Nets", 0),
    ];
    let nets_chars = ((pdf.width() - MARGIN - cols[4].0) / char_w) as usize;
    let bottom = pdf.height() - MARGIN;
    for io in [Io::Input, Io::Output] {
        let title = match io {
            Io::Input => "Inputs (X)",
            Io::Output => "Outputs (Y)",
        };
        // Each list starts on a new page.
        let mut y = f32::INFINITY;
        for r in rows.iter().filter(|r| r.io == io) {
            if y + ROW > bottom {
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
                    pdf.width() - MARGIN - 40.0,
                    MARGIN,
                    7.0,
                    Font::Regular,
                    Align::Left,
                    &format!("page {page}"),
                );
                pdf.text(MARGIN, MARGIN + 14.0, 11.0, Font::Bold, Align::Left, title);
                y = MARGIN + 34.0;
                for (x, head, _) in cols {
                    pdf.text(x, y, SIZE, Font::Bold, Align::Left, head);
                }
                y += ROW;
                pdf.line(MARGIN, y - 2.0, pdf.width() - MARGIN, y - 2.0, 0.4);
                y += 2.0;
            }
            let nets = if r.nets.is_empty() {
                "not used".to_string()
            } else {
                fit_nets(&r.nets, nets_chars)
            };
            let cells = [
                r.address.to_string(),
                io_text(r.io).to_string(),
                fit(&r.name, cols[2].2),
                fit(&r.comment, cols[3].2),
                nets,
            ];
            for ((x, _, _), text) in cols.iter().zip(&cells) {
                pdf.text(*x, y, SIZE, Font::Regular, Align::Left, text);
            }
            y += ROW;
        }
    }
    pdf.finish(&format!("{} I/O list", doc.file_name))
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
                UseKind::Set => "set coil".to_string(),
                UseKind::Reset => "reset coil".to_string(),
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
            let text = mnemonic(&ins.op, doc.rom.tables());
            let operand = match &ins.op {
                Op::Load(b)
                | Op::LoadPush(b)
                | Op::And(b)
                | Op::Or(b)
                | Op::Out(b)
                | Op::Set(b)
                | Op::Reset(b) => Some(b.address),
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
/// Room left of the left rail for the net number and step.
const LABEL_W: f32 = 40.0;
const NET_GAP: f32 = 7.0;
/// Least room right of the right rail for coil comments.
const COMMENT_W: f32 = 150.0;
const RAIL: f32 = 1.4;
const SMALL: f32 = 5.8;
const PAGE_TOP: f32 = MARGIN + 22.0;

/// The ladder, net by net on landscape A4 pages, after a title page.
///
/// Like the viewer, every net is widened to the widest one and drawn at
/// one scale, so the power rails run unbroken down each page with the net
/// number and step left of the rail.
pub fn ladder_pdf(doc: &Document) -> Vec<u8> {
    let mut pdf = Pdf::new(pdf::A4_LONG, pdf::A4_SHORT);
    title_page(&mut pdf, doc);

    let mut diagrams: Vec<_> = doc
        .rom
        .program
        .nets
        .iter()
        .map(|net| Rung::from_net(net).map(|r| Diagram::new(&r)))
        .collect();
    let rail_cols = diagrams
        .iter()
        .filter_map(|d| d.as_ref().ok().map(|d| d.cols))
        .max()
        .unwrap_or(1);
    for d in diagrams.iter_mut().flatten() {
        d.widen(rail_cols);
    }
    // One scale for all nets, shrinking only if the widest does not fit.
    let usable_w = pdf.width() - 2.0 * MARGIN - LABEL_W;
    let scale = (usable_w / (f32::from(rail_cols) * CELL_W + COMMENT_W)).min(1.0);
    let left = MARGIN + LABEL_W;
    let right = left + f32::from(rail_cols) * CELL_W * scale;
    let bottom = pdf.height() - MARGIN;

    let rails = |pdf: &mut Pdf, top: f32, bot: f32| {
        pdf.line(left, top, left, bot, RAIL);
        pdf.line(right, top, right, bot, RAIL);
    };
    let mut y = f32::INFINITY;
    let mut page_top = PAGE_TOP;
    for (net, diagram) in doc.rom.program.nets.iter().zip(&diagrams) {
        let rows = diagram.as_ref().map_or(1, |d| d.rows);
        let height = f32::from(rows) * CELL_H * scale;
        if y + height > bottom {
            if y.is_finite() {
                rails(&mut pdf, page_top, y - NET_GAP);
            }
            new_ladder_page(&mut pdf, doc);
            y = PAGE_TOP;
            page_top = y;
        }
        let mid = y + CELL_H * scale / 2.0;
        pdf.text(
            MARGIN,
            mid - 8.0,
            7.0,
            Font::Bold,
            Align::Left,
            &format!("N{:05}", net.number),
        );
        pdf.text(
            MARGIN,
            mid + 1.0,
            SMALL,
            Font::Regular,
            Align::Left,
            &format!("step {}", net.first_step().unwrap_or(0)),
        );
        match diagram {
            Ok(d) => draw_diagram(&mut pdf, doc, d, left, y, scale),
            Err(e) => pdf.text(
                left + 4.0,
                mid - SMALL / 2.0,
                SMALL,
                Font::Regular,
                Align::Left,
                &format!("cannot draw this net ({e})"),
            ),
        }
        y += height + NET_GAP;
    }
    if y.is_finite() {
        rails(&mut pdf, page_top, y - NET_GAP);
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
        pdf.width() - MARGIN - 40.0,
        MARGIN,
        7.0,
        Font::Regular,
        Align::Left,
        &format!("page {page}"),
    );
    pdf.line(
        MARGIN,
        MARGIN + 11.0,
        pdf.width() - MARGIN,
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
    // The rails are drawn per page by the caller.
    let right = x(d.cols);

    // Each run of wire cells as one line, so viewers show no joins.
    let mut wires: Vec<(u16, u16)> = d
        .cells
        .iter()
        .filter(|c| c.kind == CellKind::Wire)
        .map(|c| (c.row, c.col))
        .collect();
    wires.sort_unstable();
    wires.dedup();
    let mut i = 0;
    while i < wires.len() {
        let (row, start) = wires[i];
        let mut end = start + 1;
        while i + 1 < wires.len() && wires[i + 1] == (row, end) {
            end += 1;
            i += 1;
        }
        pdf.line(x(start), mid(row), x(end), mid(row), line);
        i += 1;
    }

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
            CellKind::Wire => {}
            CellKind::Contact(b) | CellKind::Coil(b, _) => {
                pdf.line(l, y, c - half, y, line);
                pdf.line(c + half, y, r, y, line);
                if let CellKind::Coil(_, kind) = cell.kind {
                    pdf.circle(c, y, half + 0.5, line);
                    let letter = match kind {
                        CoilKind::Set => "S",
                        CoilKind::Reset => "R",
                        CoilKind::Write => "",
                    };
                    if !letter.is_empty() {
                        let small = size * 0.8;
                        pdf.text(
                            c,
                            y - small / 2.0,
                            small,
                            Font::Regular,
                            Align::Center,
                            letter,
                        );
                    }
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
        for (i, p) in f.call.params.iter().enumerate() {
            let mut text = format_param(p);
            if let Param::Address(a) = p {
                if let Some(s) = doc.symbol(*a) {
                    text = format!("{text} {}", s.name);
                }
            }
            if let Some(v) = doc.param_value(&f.call, i) {
                text = format!("{text} {v}");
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
    fn long_net_lists_say_how_many_are_left_out() {
        let nets = [141, 142, 158, 384, 430];
        assert_eq!(fit_nets(&nets, 40), "141 142 158 384 430");
        assert_eq!(fit_nets(&nets, 14), "141 142 158 +2");
        assert_eq!(fit_nets(&nets, 13), "141 142 +3");
        assert_eq!(fit_nets(&[], 10), "");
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
