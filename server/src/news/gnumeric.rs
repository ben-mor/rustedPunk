//! Reads the cells of a Gnumeric file (gzipped XML). Only what the news
//! import needs: each sheet's cells as text. Formulas are not evaluated (the
//! file keeps no computed values); a formula cell reads as its formula text.

use flate2::read::GzDecoder;
use std::collections::BTreeMap;
use std::fmt;
use std::io::Read;

const NS: &str = "http://www.gnumeric.org/v10.dtd";

/// Gnumeric's `ValueType` for numbers.
const FLOAT: &str = "40";

#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub name: String,
    /// `(row, column)`, both 0-based, to the cell.
    pub cells: BTreeMap<(u32, u32), Cell>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub text: String,
    /// A literal number (not a formula).
    pub number: Option<f64>,
}

impl Sheet {
    /// The cell's text, empty if there is no cell.
    pub fn text(&self, row: u32, col: u32) -> &str {
        self.cells.get(&(row, col)).map_or("", |c| c.text.as_str())
    }

    pub fn number(&self, row: u32, col: u32) -> Option<f64> {
        self.cells.get(&(row, col)).and_then(|c| c.number)
    }

    pub fn max_row(&self) -> u32 {
        self.cells.keys().map(|&(r, _)| r).max().unwrap_or(0)
    }

    pub fn max_col(&self) -> u32 {
        self.cells.keys().map(|&(_, c)| c).max().unwrap_or(0)
    }
}

#[derive(Debug)]
pub enum GnumericError {
    Io(std::io::Error),
    Xml(roxmltree::Error),
    /// Valid XML, but not what Gnumeric writes.
    Format(String),
}

impl fmt::Display for GnumericError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GnumericError::Io(e) => write!(f, "cannot read the Gnumeric file: {e}"),
            GnumericError::Xml(e) => write!(f, "the Gnumeric file is not valid XML: {e}"),
            GnumericError::Format(e) => write!(f, "unexpected Gnumeric file: {e}"),
        }
    }
}

impl std::error::Error for GnumericError {}

/// Reads a `.gnumeric` file (gzipped; plain XML works too).
pub fn read_file(path: &std::path::Path) -> Result<Vec<Sheet>, GnumericError> {
    let bytes = std::fs::read(path).map_err(GnumericError::Io)?;
    parse(&bytes)
}

pub fn parse(bytes: &[u8]) -> Result<Vec<Sheet>, GnumericError> {
    let xml = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut text = String::new();
        GzDecoder::new(bytes)
            .read_to_string(&mut text)
            .map_err(GnumericError::Io)?;
        text
    } else {
        String::from_utf8(bytes.to_vec())
            .map_err(|e| GnumericError::Format(format!("not UTF-8: {e}")))?
    };
    parse_xml(&xml)
}

fn parse_xml(xml: &str) -> Result<Vec<Sheet>, GnumericError> {
    let doc = roxmltree::Document::parse(xml).map_err(GnumericError::Xml)?;
    let is = |node: &roxmltree::Node, name: &str| node.has_tag_name((NS, name));
    let mut sheets = Vec::new();
    for sheet in doc.descendants().filter(|n| is(n, "Sheet")) {
        let name = sheet
            .children()
            .find(|n| is(n, "Name"))
            .and_then(|n| n.text())
            .unwrap_or_default()
            .to_string();
        let mut cells = BTreeMap::new();
        for cell in sheet.descendants().filter(|n| is(n, "Cell")) {
            let coord = |attr| -> Result<u32, GnumericError> {
                cell.attribute(attr)
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| GnumericError::Format(format!("cell without {attr}")))
            };
            let (row, col) = (coord("Row")?, coord("Col")?);
            let text = cell.text().unwrap_or_default().to_string();
            let number = (cell.attribute("ValueType") == Some(FLOAT))
                .then(|| text.trim().parse().ok())
                .flatten();
            cells.insert((row, col), Cell { text, number });
        }
        sheets.push(Sheet { name, cells });
    }
    if sheets.is_empty() {
        return Err(GnumericError::Format("no sheets".to_string()));
    }
    Ok(sheets)
}

/// A test cell: `(row, col, value_type, text)`.
#[cfg(test)]
pub type FixtureCell<'a> = (u32, u32, &'a str, &'a str);

/// Test helper: a minimal Gnumeric document with the given sheets.
#[cfg(test)]
pub fn fixture(sheets: &[(&str, Vec<FixtureCell>)]) -> String {
    let escape = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let mut xml = format!("<?xml version=\"1.0\"?>\n<gnm:Workbook xmlns:gnm=\"{NS}\"><gnm:Sheets>");
    for (name, cells) in sheets {
        xml.push_str(&format!(
            "<gnm:Sheet><gnm:Name>{}</gnm:Name><gnm:Cells>",
            escape(name)
        ));
        for (row, col, value_type, text) in cells {
            xml.push_str(&format!(
                "<gnm:Cell Row=\"{row}\" Col=\"{col}\" ValueType=\"{value_type}\">{}</gnm:Cell>",
                escape(text)
            ));
        }
        xml.push_str("</gnm:Cells></gnm:Sheet>");
    }
    xml.push_str("</gnm:Sheets></gnm:Workbook>");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use std::io::Write;

    #[test]
    fn reads_cells_of_gzipped_and_plain_files() {
        let xml = fixture(&[
            ("First", vec![(0, 1, "60", "a & b"), (2, 0, "40", "12")]),
            ("Second", vec![(1, 1, "60", "x")]),
        ]);
        let mut gz = GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(xml.as_bytes()).unwrap();
        let zipped = gz.finish().unwrap();

        for bytes in [zipped.as_slice(), xml.as_bytes()] {
            let sheets = parse(bytes).unwrap();
            assert_eq!(sheets.len(), 2);
            assert_eq!(sheets[0].name, "First");
            assert_eq!(sheets[0].text(0, 1), "a & b");
            assert_eq!(sheets[0].number(0, 1), None);
            assert_eq!(sheets[0].number(2, 0), Some(12.0));
            assert_eq!(sheets[0].text(5, 5), "");
            assert_eq!((sheets[0].max_row(), sheets[0].max_col()), (2, 1));
            assert_eq!(sheets[1].text(1, 1), "x");
        }
    }

    #[test]
    fn rejects_files_without_sheets() {
        assert!(matches!(parse(b"<x/>"), Err(GnumericError::Format(_))));
        assert!(matches!(parse(b"<x"), Err(GnumericError::Xml(_))));
    }
}
