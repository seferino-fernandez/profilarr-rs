//! Tables sized to the terminal, one line per row.

use std::io::{self, Write};

use comfy_table::{Attribute, Cell, ContentArrangement, Row, Table};

use super::cell::without_escapes;
use super::{Look, TableWidth};

/// Builds a table of `rows` under `headers`, each stripped of escape
/// sequences.
///
/// On a bounded width a cell too long for its column is cut to one line
/// ending in `…`; a cell holding a line break is cut there at any width.
pub(crate) fn table(headers: &[&str], rows: Vec<Vec<String>>, look: Look) -> Table {
    let mut table = Table::new();
    table
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_truncation_indicator("…");
    match look.width {
        TableWidth::Unbounded => {
            table.force_no_tty();
        }
        TableWidth::Columns(columns) => {
            table.force_no_tty().set_width(columns);
        }
        // comfy-table asks the terminal behind stdout for its width.
        TableWidth::Terminal => {}
    }
    if look.colour {
        table.enforce_styling();
    }
    table.set_header(headers.iter().map(|header| {
        let cell = Cell::new(without_escapes(header));
        if look.colour {
            cell.add_attribute(Attribute::Bold)
        } else {
            cell
        }
    }));
    for cells in rows {
        let mut row = Row::from(
            cells
                .iter()
                .map(|cell| without_escapes(cell))
                .collect::<Vec<_>>(),
        );
        row.max_height(1);
        table.add_row(row);
    }
    table
}

/// Writes the table of `rows` under `headers` and a line ending.
pub(crate) fn write_table(
    out: &mut dyn Write,
    headers: &[&str],
    rows: Vec<Vec<String>>,
    look: Look,
) -> io::Result<()> {
    writeln!(out, "{}", table(headers, rows, look))
}

#[cfg(test)]
mod tests {
    use super::{Look, TableWidth, table};

    fn render(cells: &[&str], width: TableWidth, colour: bool) -> String {
        let row = cells.iter().map(|cell| (*cell).to_owned()).collect();
        table(&["Name", "Path"], vec![row], Look { width, colour }).to_string()
    }

    #[test]
    fn a_long_cell_is_cut_to_one_line_at_80_columns() {
        let long = "x".repeat(300);
        let rendered = render(&["Show", &long], TableWidth::Columns(80), false);
        assert!(rendered.contains('…'), "{rendered}");
        assert!(!rendered.contains("..."), "{rendered}");
        assert_eq!(rendered.lines().count(), 5, "{rendered}");
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 80),
            "{rendered}"
        );
    }

    #[test]
    fn a_long_cell_is_whole_when_unbounded() {
        let long = "x".repeat(300);
        let rendered = render(&["Show", &long], TableWidth::Unbounded, false);
        assert!(rendered.contains(&long), "{rendered}");
        assert!(!rendered.contains('…'), "{rendered}");
    }

    #[test]
    fn a_line_break_ends_the_cell_at_any_width() {
        let rendered = render(&["first\nsecond", "p"], TableWidth::Unbounded, false);
        assert!(rendered.contains("first…"), "{rendered}");
        assert!(!rendered.contains("second"), "{rendered}");
    }

    #[test]
    fn headers_are_bold_only_with_colour() {
        let plain = render(&["a", "b"], TableWidth::Unbounded, false);
        assert!(!plain.contains('\u{1b}'), "{plain:?}");
        let coloured = render(&["a", "b"], TableWidth::Unbounded, true);
        assert!(coloured.contains("\u{1b}[1m"), "{coloured:?}");
    }
}
