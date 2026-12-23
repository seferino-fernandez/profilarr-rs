//! CSV written one row at a time.

use std::io::{self, Write};

/// Writes one CSV record and its line ending.
///
/// A field is quoted when it holds a comma, a quote, a line feed or a
/// carriage return; quotes inside it are doubled.
pub(crate) fn write_record<'a>(
    out: &mut dyn Write,
    fields: impl IntoIterator<Item = &'a str>,
) -> io::Result<()> {
    for (index, field) in fields.into_iter().enumerate() {
        if index > 0 {
            out.write_all(b",")?;
        }
        write_field(out, field)?;
    }
    out.write_all(b"\n")
}

fn write_field(out: &mut dyn Write, field: &str) -> io::Result<()> {
    if !field.contains([',', '"', '\n', '\r']) {
        return out.write_all(field.as_bytes());
    }
    out.write_all(b"\"")?;
    for (index, part) in field.split('"').enumerate() {
        if index > 0 {
            out.write_all(b"\"\"")?;
        }
        out.write_all(part.as_bytes())?;
    }
    out.write_all(b"\"")
}

#[cfg(test)]
mod tests {
    use super::write_record;

    fn record(fields: &[&str]) -> String {
        let mut out = Vec::new();
        write_record(&mut out, fields.iter().copied()).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn plain_fields_are_bare() {
        assert_eq!(record(&["hello", "", "7"]), "hello,,7\n");
    }

    #[test]
    fn separators_quotes_and_line_breaks_are_quoted() {
        assert_eq!(record(&["hello,world"]), "\"hello,world\"\n");
        assert_eq!(record(&[r#"say "hi""#]), "\"say \"\"hi\"\"\"\n");
        assert_eq!(record(&["line1\nline2"]), "\"line1\nline2\"\n");
        assert_eq!(record(&["a\rb"]), "\"a\rb\"\n");
        assert_eq!(record(&[r#"a,"b""#]), "\"a,\"\"b\"\"\"\n");
    }
}
