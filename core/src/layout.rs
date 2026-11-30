//! Placing a [`Rung`] on a grid for drawing.
//!
//! Grid units: one column per contact, one row per parallel branch. The
//! left power rail is the left edge of column 0, the right rail the right
//! edge of the last column. Series logic runs left to right; parallel
//! branches stack downwards, joined by vertical links on both sides. Coils
//! sit in the last column, one per row. A functional instruction is a box
//! with one input pin per input condition.

use crate::rung::{CoilKind, Logic, Rung};
use crate::{BitOperand, FunctionCall};

/// Coils are placed at least this far right, so short rungs line up.
pub const MIN_COIL_COLUMN: u16 = 7;
/// Text lines a function box shows per grid row.
pub const FUNCTION_LINES_PER_ROW: usize = 2;
/// Width of a function box in columns.
pub const FUNCTION_COLUMNS: u16 = 2;

/// A placed rung.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagram {
    pub cols: u16,
    pub rows: u16,
    pub cells: Vec<Cell>,
    pub links: Vec<Link>,
    pub function: Option<FunctionBox>,
}

/// One grid cell's content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub col: u16,
    pub row: u16,
    pub kind: CellKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellKind {
    Contact(BitOperand),
    /// A coil: its bit and how it writes it.
    Coil(BitOperand, CoilKind),
    /// Plain horizontal wire.
    Wire,
}

/// A vertical connection on the left edge of `col`, from the middle of
/// row `top` to the middle of row `bottom`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link {
    pub col: u16,
    pub top: u16,
    pub bottom: u16,
}

/// A functional-instruction box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionBox {
    pub col: u16,
    pub row: u16,
    pub cols: u16,
    pub rows: u16,
    /// Rows where input conditions enter the box, top to bottom.
    pub input_rows: Vec<u16>,
    pub call: FunctionCall,
}

impl Diagram {
    /// Lay out a rung.
    pub fn new(rung: &Rung) -> Diagram {
        let mut d = Diagram {
            cols: 0,
            rows: 0,
            cells: Vec::new(),
            links: Vec::new(),
            function: None,
        };

        // Inputs, stacked; each padded with wire to a common width.
        let width = rung.inputs.iter().map(|l| measure(l).0).max().unwrap_or(0);
        let mut row = 0;
        let mut input_rows = Vec::new();
        for logic in &rung.inputs {
            let (w, h) = d.place(logic, 0, row);
            d.wire(w, width, row);
            input_rows.push(row);
            row += h;
        }
        let mut rows = row;

        // Function box after the inputs.
        let mut next_col = width;
        if let Some(call) = &rung.function {
            if rung.inputs.is_empty() {
                d.wire(0, 1, 0);
                next_col = 1;
                input_rows.push(0);
            }
            let lines = 1 + call.params.len();
            let box_rows = (lines.div_ceil(FUNCTION_LINES_PER_ROW) as u16)
                .max(rows)
                .max(1);
            d.function = Some(FunctionBox {
                col: next_col,
                row: 0,
                cols: FUNCTION_COLUMNS,
                rows: box_rows,
                input_rows,
                call: call.clone(),
            });
            next_col += FUNCTION_COLUMNS;
            rows = rows.max(box_rows);
        }

        // Coils in the last column, joined on their left.
        if rung.coils.is_empty() {
            // No coil (e.g. a compare or jump): run a wire to the right
            // rail so it lines up with rungs that have coils.
            let rail = next_col.max(MIN_COIL_COLUMN + 1);
            d.wire(next_col, rail, 0);
            d.cols = rail;
        } else {
            let coil_col = next_col.max(MIN_COIL_COLUMN);
            d.wire(next_col, coil_col, 0);
            for (i, coil) in rung.coils.iter().enumerate() {
                d.cells.push(Cell {
                    col: coil_col,
                    row: i as u16,
                    kind: CellKind::Coil(coil.bit, coil.kind),
                });
            }
            let k = rung.coils.len() as u16;
            if k > 1 {
                d.links.push(Link {
                    col: coil_col,
                    top: 0,
                    bottom: k - 1,
                });
            }
            d.cols = coil_col + 1;
            rows = rows.max(k);
        }
        d.rows = rows.max(1);
        d
    }

    /// Move the right rail out to `cols` (no-op if already that wide):
    /// coils shift to the new last column and row 0 is wired up to them,
    /// so diagrams of different widths share one right rail.
    pub fn widen(&mut self, cols: u16) {
        if cols <= self.cols {
            return;
        }
        let old = self.cols;
        let has_coils = self
            .cells
            .iter()
            .any(|c| matches!(c.kind, CellKind::Coil(..)));
        if has_coils {
            let (from, to) = (old - 1, cols - 1);
            for cell in &mut self.cells {
                if matches!(cell.kind, CellKind::Coil(..)) {
                    cell.col = to;
                }
            }
            for link in &mut self.links {
                if link.col == from {
                    link.col = to;
                }
            }
            self.wire(from, to, 0);
        } else {
            self.wire(old, cols, 0);
        }
        self.cols = cols;
    }

    fn wire(&mut self, from: u16, to: u16, row: u16) {
        for col in from..to {
            self.cells.push(Cell {
                col,
                row,
                kind: CellKind::Wire,
            });
        }
    }

    /// Place `logic` with its top-left at (`col`, `row`); returns its size.
    fn place(&mut self, logic: &Logic, col: u16, row: u16) -> (u16, u16) {
        match logic {
            Logic::Contact(b) => {
                self.cells.push(Cell {
                    col,
                    row,
                    kind: CellKind::Contact(*b),
                });
                (1, 1)
            }
            Logic::Series(items) => {
                let (mut c, mut h) = (col, 1);
                for item in items {
                    let (w, ih) = self.place(item, c, row);
                    c += w;
                    h = h.max(ih);
                }
                (c - col, h)
            }
            Logic::Parallel(items) => {
                let width = measure(logic).0;
                let (mut r, mut last) = (row, row);
                for item in items {
                    let (w, h) = self.place(item, col, r);
                    self.wire(col + w, col + width, r);
                    last = r;
                    r += h;
                }
                for c in [col, col + width] {
                    self.links.push(Link {
                        col: c,
                        top: row,
                        bottom: last,
                    });
                }
                (width, r - row)
            }
        }
    }
}

/// Size of `logic` in grid units.
pub fn measure(logic: &Logic) -> (u16, u16) {
    match logic {
        Logic::Contact(_) => (1, 1),
        Logic::Series(items) => items
            .iter()
            .map(measure)
            .fold((0, 1), |(w, h), (iw, ih)| (w + iw, h.max(ih))),
        Logic::Parallel(items) => items
            .iter()
            .map(measure)
            .fold((0, 0), |(w, h), (iw, ih)| (w.max(iw), h + ih)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Op;
    use crate::rung::tests::{bit, net};

    fn diagram(ops: Vec<Op>) -> Diagram {
        Diagram::new(&Rung::from_net(&net(ops)).unwrap())
    }

    fn contacts(d: &Diagram) -> Vec<(u16, u16, String)> {
        d.cells
            .iter()
            .filter_map(|c| match c.kind {
                CellKind::Contact(b) => Some((c.col, c.row, b.address.to_string())),
                CellKind::Coil(b, _) => Some((c.col, c.row, format!("({})", b.address))),
                CellKind::Wire => None,
            })
            .collect()
    }

    #[test]
    fn series_and_parallel_positions() {
        // (¬X1.0 · R6.5) ∥ R0.0  →  coil R0.0
        let d = diagram(vec![
            Op::Load(bit("X1.0", true)),
            Op::And(bit("R6.5", false)),
            Op::Or(bit("R0.0", false)),
            Op::Out(bit("R0.0", false)),
        ]);
        assert_eq!(
            contacts(&d),
            [
                (0, 0, "X1.0".into()),
                (1, 0, "R6.5".into()),
                (0, 1, "R0.0".into()),
                (7, 0, "(R0.0)".into()),
            ]
        );
        assert_eq!((d.cols, d.rows), (8, 2));
        // Branch R0.0 is padded to width 2, links on both sides.
        assert!(d.cells.contains(&Cell {
            col: 1,
            row: 1,
            kind: CellKind::Wire
        }));
        assert_eq!(
            d.links,
            [
                Link {
                    col: 0,
                    top: 0,
                    bottom: 1
                },
                Link {
                    col: 2,
                    top: 0,
                    bottom: 1
                }
            ]
        );
    }

    #[test]
    fn several_coils_share_a_link() {
        let d = diagram(vec![
            Op::Load(bit("R0.0", true)),
            Op::Out(bit("G8.4", false)),
            Op::Out(bit("G1008.4", false)),
        ]);
        assert_eq!((d.cols, d.rows), (8, 2));
        assert_eq!(
            d.links,
            [Link {
                col: 7,
                top: 0,
                bottom: 1
            }]
        );
    }

    #[test]
    fn function_box_with_two_inputs_and_a_coil() {
        let call = FunctionCall {
            number: 36,
            name: "ADDB".into(),
            params: vec![crate::Param::Number(1); 4],
            hidden: vec![],
        };
        let d = diagram(vec![
            Op::Load(bit("R2.7", false)),
            Op::LoadPush(bit("F1.7", false)),
            Op::Function(call),
            Op::Out(bit("R0.3", false)),
        ]);
        let f = d.function.as_ref().unwrap();
        assert_eq!((f.col, f.rows, f.input_rows.clone()), (1, 3, vec![0, 1]));
        assert_eq!((d.cols, d.rows), (8, 3));
    }

    #[test]
    fn widening_moves_coils_to_the_new_rail() {
        let mut d = diagram(vec![
            Op::Load(bit("R0.0", true)),
            Op::Out(bit("G8.4", false)),
            Op::Out(bit("G1008.4", false)),
        ]);
        d.widen(11);
        assert_eq!(d.cols, 11);
        assert_eq!(
            contacts(&d),
            [
                (0, 0, "R0.0".into()),
                (10, 0, "(G8.4)".into()),
                (10, 1, "(G1008.4)".into())
            ]
        );
        assert_eq!(
            d.links,
            [Link {
                col: 10,
                top: 0,
                bottom: 1
            }]
        );
        // Row 0 is wired continuously from the contact to the coil.
        for col in 1..10 {
            assert!(
                d.cells
                    .iter()
                    .any(|c| c.col == col && c.row == 0 && c.kind == CellKind::Wire),
                "col {col}"
            );
        }

        // Without coils the wire runs to the rail; narrowing does nothing.
        let mut d = diagram(vec![Op::Function(FunctionCall {
            number: 1,
            name: "END1".into(),
            params: vec![],
            hidden: vec![],
        })]);
        d.widen(10);
        let wired = d
            .cells
            .iter()
            .filter(|c| c.row == 0 && c.kind == CellKind::Wire);
        assert_eq!(wired.count(), 1 + 10 - 3);
        d.widen(4);
        assert_eq!(d.cols, 10);
    }

    #[test]
    fn function_without_inputs_is_fed_from_the_rail() {
        let call = FunctionCall {
            number: 1,
            name: "END1".into(),
            params: vec![],
            hidden: vec![],
        };
        let d = diagram(vec![Op::Function(call)]);
        let f = d.function.as_ref().unwrap();
        assert_eq!((f.col, f.rows, f.input_rows.clone()), (1, 1, vec![0]));
        assert_eq!((d.cols, d.rows), (MIN_COIL_COLUMN + 1, 1));
    }
}
