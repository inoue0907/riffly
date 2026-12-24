//! Rows, columns and moving between cells.

use super::{Page, Position, types};

impl Page {
    /// The table the caret is in, with its cell.
    pub fn cell(&self) -> Option<(usize, (usize, usize))> {
        let head = self.head();
        head.cell.map(|cell| (head.block, cell))
    }

    /// Adds an empty row. Nothing goes above the header: it would stop being
    /// the first row.
    pub fn insert_row(&mut self, ix: usize, row: usize) {
        let rows = &mut self.block_mut(ix).rows;
        let row = row.clamp(1, rows.len());
        let width = rows[0].len();
        rows.insert(row, vec![String::new(); width]);
        self.shift_cells(ix, |at| if at.0 >= row { (at.0 + 1, at.1) } else { at });
    }

    pub fn insert_column(&mut self, ix: usize, column: usize) {
        let rows = &mut self.block_mut(ix).rows;
        let column = column.min(rows[0].len());
        for row in rows {
            row.insert(column, String::new());
        }
        self.shift_cells(ix, |at| if at.1 >= column { (at.0, at.1 + 1) } else { at });
    }

    pub fn delete_row(&mut self, ix: usize, row: usize) -> bool {
        let rows = &mut self.block_mut(ix).rows;
        if rows.len() == 1 || row >= rows.len() {
            return false;
        }
        rows.remove(row);
        self.shift_cells(ix, |at| if at.0 > row { (at.0 - 1, at.1) } else { at });
        true
    }

    pub fn delete_column(&mut self, ix: usize, column: usize) -> bool {
        let rows = &mut self.block_mut(ix).rows;
        if rows[0].len() == 1 || column >= rows[0].len() {
            return false;
        }
        for row in rows {
            row.remove(column);
        }
        self.shift_cells(ix, |at| if at.1 > column { (at.0, at.1 - 1) } else { at });
        true
    }

    /// Keeps the selection in the cells it was in.
    fn shift_cells(&mut self, ix: usize, to: impl Fn((usize, usize)) -> (usize, usize)) {
        for end in [&mut self.selection.anchor, &mut self.selection.head] {
            if end.block == ix {
                end.cell = end.cell.map(&to);
            }
        }
        self.settle();
    }

    /// Tab and Shift+Tab in a table. `true` when that added a row.
    pub fn tab_cell(&mut self, forward: bool) -> bool {
        let Some((ix, cell)) = self.cell() else {
            return false;
        };
        if let Some(next) = self.neighbour_cell(ix, cell, forward) {
            self.place_caret(self.cell_end(ix, next));
            return false;
        }
        if !forward {
            return false;
        }
        let row = self.blocks[ix].rows.len();
        self.insert_row(ix, row);
        self.place_caret(Position::in_cell(ix, (row, 0), 0));
        true
    }

    pub fn is_table(&self, ix: usize) -> bool {
        self.blocks[ix].is(types::TABLE)
    }
}
