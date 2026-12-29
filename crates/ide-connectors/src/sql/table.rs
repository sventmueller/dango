//! What a statement brings, cut to what an agent can read.

use serde_json::{Map, Value, json};

/// How many characters of a value are shown.
const CELL: usize = 2000;
/// How many bytes all rows have together.
const WHOLE: usize = 200_000;

/// The rows of one answer, each an object by its columns.
pub(super) struct Table {
    columns: Vec<String>,
    rows: Vec<Value>,
    size: usize,
    most: usize,
    /// Whether there was more than fits.
    more: bool,
}

impl Table {
    pub(super) fn new(names: impl IntoIterator<Item = String>, most: usize) -> Table {
        let mut columns: Vec<String> = Vec::new();
        for name in names {
            let mut own = name.clone();
            let mut number = 2;
            while columns.contains(&own) {
                own = format!("{name}_{number}");
                number += 1;
            }
            columns.push(own);
        }
        Table {
            columns,
            rows: Vec::new(),
            size: 0,
            most,
            more: false,
        }
    }

    /// Whether it took `cells` as a row, after which it is full if not.
    pub(super) fn add(&mut self, cells: impl IntoIterator<Item = Value>) -> bool {
        if self.more || self.rows.len() >= self.most {
            self.more = true;
            return false;
        }
        let row: Map<String, Value> = self.columns.iter().cloned().zip(cells.into_iter().map(cut)).collect();
        let row = Value::Object(row);
        let size = row.to_string().len();
        if self.size + size > WHOLE {
            self.more = true;
            return false;
        }
        self.size += size;
        self.rows.push(row);
        true
    }

    pub(super) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub(super) fn into_json(self) -> Value {
        if self.more {
            json!({"rows": self.rows, "more": "Not all rows fit here. Ask for fewer rows or columns."})
        } else {
            json!({"rows": self.rows})
        }
    }

    /// The same for a statement that did something.
    pub(super) fn json(self, done: &str) -> Value {
        if self.columns.is_empty() {
            return json!({"done": done});
        }
        let mut all = self.into_json();
        all["done"] = done.into();
        all
    }
}

/// The start of what a database says went wrong, which may quote a whole statement or value.
pub(super) fn start(text: &str) -> String {
    text.chars().take(CELL / 2).collect()
}

fn cut(value: Value) -> Value {
    let Value::String(text) = value else { return value };
    let Some((end, _)) = text.char_indices().nth(CELL) else {
        return Value::String(text);
    };
    let whole = text.chars().count();
    format!("{}… (cut, {whole} characters in all)", &text[..end]).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_cut_in_rows_bytes_and_values_and_says_so() {
        let mut table = Table::new(["a".to_owned(), "a".to_owned()], 2);
        assert!(table.add([json!(1), json!("ä".repeat(CELL))]));
        assert!(table.add([json!(null), json!("ä".repeat(CELL + 1))]));
        assert!(!table.add([json!(3), json!(4)]));
        let shown = table.into_json();
        assert_eq!(
            (&shown["rows"][0]["a"], &shown["rows"][1]["a"]),
            (&json!(1), &json!(null))
        );
        assert_eq!(shown["rows"][0]["a_2"], json!("ä".repeat(CELL)));
        let cut = shown["rows"][1]["a_2"].as_str().unwrap();
        assert!(cut.ends_with("… (cut, 2001 characters in all)"), "{cut}");
        assert!(shown["more"].is_string());

        let mut wide = Table::new((0..300).map(|column| column.to_string()), 9);
        assert!(!wide.add((0..300).map(|_| json!("x".repeat(CELL)))));
        assert!(wide.is_empty() && wide.into_json()["more"].is_string());
    }
}
