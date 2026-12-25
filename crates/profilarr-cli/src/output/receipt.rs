//! What a write did: the operation, the IDs it touched, how many, and
//! whether Profilarr has only queued it.

use std::io::{self, Write};

use serde::ser::{Serialize, SerializeMap, Serializer};
use serde_json::Value;

use super::cell::{Medium, cell};
use super::csv::write_record;
use super::table::write_table;
use super::{Look, OutputFormat};

/// What a receipt's IDs identify: the JSON key of the ID array and the
/// table and CSV header of their column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Noun {
    key: &'static str,
    header: &'static str,
}

impl Noun {
    /// Linked databases.
    pub(crate) const DATABASE: Self = Self {
        key: "databaseIds",
        header: "Database IDs",
    };
    /// Jobs a write queued.
    pub(crate) const JOB: Self = Self {
        key: "jobIds",
        header: "Job IDs",
    };
    /// Backup archives, identified by file name.
    pub(crate) const BACKUP: Self = Self {
        key: "backupIds",
        header: "Backup IDs",
    };
}

/// A write's receipt.
///
/// JSON is `{"operation", "<noun>Ids", "count", "queued"}` in that order;
/// a write to a singleton such as the backup settings has no IDs and drops
/// that key. Table and CSV show it as one row.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Receipt {
    operation: &'static str,
    /// The IDs touched, as a JSON array, and what they identify.
    target: Option<(Noun, Value)>,
    count: usize,
    queued: bool,
}

impl Receipt {
    /// `operation` touched `ids` of `noun`, and finished.
    pub(crate) fn ids<I: Into<Value>>(
        operation: &'static str,
        noun: Noun,
        ids: impl IntoIterator<Item = I>,
    ) -> Self {
        let ids: Vec<Value> = ids.into_iter().map(Into::into).collect();
        Self {
            operation,
            count: ids.len(),
            target: Some((noun, Value::Array(ids))),
            queued: false,
        }
    }

    /// `operation` changed one singleton, which has no ID.
    pub(crate) const fn singleton(operation: &'static str) -> Self {
        Self {
            operation,
            target: None,
            count: 1,
            queued: false,
        }
    }

    /// Marks the operation as queued in Profilarr rather than finished.
    #[must_use]
    pub(crate) const fn queued(mut self) -> Self {
        self.queued = true;
        self
    }

    fn headers(&self) -> Vec<&'static str> {
        let mut headers = vec!["Operation"];
        if let Some((noun, _)) = &self.target {
            headers.push(noun.header);
        }
        headers.extend(["Count", "Queued"]);
        headers
    }

    fn row(&self, medium: Medium) -> Vec<String> {
        let mut row = vec![self.operation.to_owned()];
        if let Some((_, ids)) = &self.target {
            row.push(cell(Some(ids), medium));
        }
        row.push(self.count.to_string());
        row.push(cell(Some(&Value::Bool(self.queued)), medium));
        row
    }

    /// Writes the receipt in `format`.
    pub(crate) fn write(
        &self,
        out: &mut dyn Write,
        format: OutputFormat,
        look: Look,
    ) -> io::Result<()> {
        match format {
            OutputFormat::Json => super::json::write_json(out, self),
            OutputFormat::Csv => {
                write_record(out, self.headers())?;
                write_record(out, self.row(Medium::Csv).iter().map(String::as_str))
            }
            OutputFormat::Table => {
                write_table(out, &self.headers(), vec![self.row(Medium::Table)], look)
            }
        }
    }
}

impl Serialize for Receipt {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("operation", self.operation)?;
        if let Some((noun, ids)) = &self.target {
            map.serialize_entry(noun.key, ids)?;
        }
        map.serialize_entry("count", &self.count)?;
        map.serialize_entry("queued", &self.queued)?;
        map.end()
    }
}

#[cfg(test)]
mod tests {
    use super::{Noun, Receipt};
    use crate::output::{OutputFormat, PLAIN};

    fn written(receipt: &Receipt, format: OutputFormat) -> String {
        let mut out = Vec::new();
        receipt.write(&mut out, format, PLAIN).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn json_keeps_the_contract_order() {
        let receipt = Receipt::ids("delete", Noun::DATABASE, [3_u64]);
        assert_eq!(
            serde_json::to_string(&receipt).unwrap(),
            r#"{"operation":"delete","databaseIds":[3],"count":1,"queued":false}"#
        );
        let queued = Receipt::ids("create", Noun::JOB, [42_u64]).queued();
        assert_eq!(
            serde_json::to_string(&queued).unwrap(),
            r#"{"operation":"create","jobIds":[42],"count":1,"queued":true}"#
        );
    }

    #[test]
    fn a_singleton_has_no_ids() {
        assert_eq!(
            serde_json::to_string(&Receipt::singleton("update")).unwrap(),
            r#"{"operation":"update","count":1,"queued":false}"#
        );
        assert_eq!(
            written(&Receipt::singleton("update"), OutputFormat::Csv),
            "Operation,Count,Queued\nupdate,1,false\n"
        );
    }

    #[test]
    fn csv_is_one_row_with_ids_joined() {
        let receipt = Receipt::ids("delete", Noun::BACKUP, ["a.tar.gz", "b.tar.gz"]);
        assert_eq!(
            written(&receipt, OutputFormat::Csv),
            "Operation,Backup IDs,Count,Queued\ndelete,\"a.tar.gz, b.tar.gz\",2,false\n"
        );
    }
}
