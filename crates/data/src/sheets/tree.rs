//! Between nested values (JSON, YAML, XML) and tables.
use super::infer;
use super::table::{Cell, MAX_EXACT, Sheet};
use indexmap::IndexSet;
use serde_json::{Map, Number, Value};

pub const ATTRIBUTE: char = '@';
/// Column and sheet for loose values that have no name of their own.
const VALUE: &str = "value";
/// Element for each row of a sheet written as XML.
const ROW: &str = "row";

/// One sheet gives a list of records, several give an object with a list per sheet.
pub fn sheets_to_tree(mut sheets: Vec<Sheet>) -> Value {
    if sheets.len() == 1 {
        return records(sheets.remove(0));
    }
    let mut out = Map::new();
    for sheet in sheets {
        out.insert(sheet.name.clone(), records(sheet));
    }
    Value::Object(out)
}

/// XML needs a root and a name for each row.
pub fn sheets_to_xml_tree(mut sheets: Vec<Sheet>) -> Value {
    let rows = |sheet| Value::Object(Map::from_iter([(ROW.to_string(), records(sheet))]));
    if sheets.len() == 1 {
        return Value::Object(Map::from_iter([("data".to_string(), rows(sheets.remove(0)))]));
    }
    let pages: Map<String, Value> = sheets.into_iter().map(|s| (s.name.clone(), rows(s))).collect();
    Value::Object(Map::from_iter([("workbook".to_string(), Value::Object(pages))]))
}

fn records(sheet: Sheet) -> Value {
    let names = sheet.column_names();
    let rows = sheet.rows.into_iter().skip(1).filter(|r| r.iter().any(|c| !c.is_empty()));
    rows.map(|row| {
        let mut cells = row.into_iter();
        Value::Object(names.iter().map(|n| (n.clone(), to_value(cells.next().unwrap_or_default()))).collect())
    })
    .collect()
}

fn to_value(cell: Cell) -> Value {
    match cell {
        Cell::Empty => Value::Null,
        Cell::Text(s) | Cell::Date(s) => Value::String(s),
        Cell::Bool(b) => Value::Bool(b),
        Cell::Formatted(cell, _) => to_value(*cell),
        Cell::Number(n) if n.fract() == 0.0 && n.abs() <= MAX_EXACT => Value::Number((n as i64).into()),
        Cell::Number(n) => Number::from_f64(n).map_or(Value::Null, Value::Number),
    }
}

/// Finds the tables inside any value. Nothing is dropped: what is not a list of records ends up
/// in a sheet with a single row.
pub fn to_sheets(value: Value, name: &str) -> Vec<Sheet> {
    let sheets = match value {
        Value::Array(items) => vec![table(name, items)],
        Value::Object(map) => object_sheets(map, name),
        other => vec![table(name, vec![other])],
    };
    sheets.into_iter().filter(|s| !s.rows.is_empty()).collect::<Vec<_>>().or_blank(name)
}

trait OrBlank {
    fn or_blank(self, name: &str) -> Vec<Sheet>;
}

impl OrBlank for Vec<Sheet> {
    fn or_blank(mut self, name: &str) -> Vec<Sheet> {
        if self.is_empty() {
            self.push(Sheet { name: name.into(), rows: Vec::new() });
        }
        self
    }
}

fn object_sheets(mut map: Map<String, Value>, name: &str) -> Vec<Sheet> {
    // A single wrapper, such as an XML root or {"data": {...}}, says nothing by itself.
    if map.len() == 1
        && let Some(Value::Object(inner)) = map.values_mut().next()
    {
        return object_sheets(std::mem::take(inner), name);
    }
    let only_child = map.len() == 1;
    let (lists, rest): (Vec<_>, Vec<_>) = map.into_iter().partition(|(_, v)| is_table(v));
    if lists.is_empty() {
        return vec![table(name, vec![Value::Object(rest.into_iter().collect())])];
    }
    let mut sheets: Vec<Sheet> = Vec::new();
    for (key, value) in lists {
        let title = if only_child { name } else { &key };
        sheets.push(table(title, unwrap_table(value)));
    }
    if !rest.is_empty() {
        sheets.push(table(name, vec![Value::Object(rest.into_iter().collect())]));
    }
    sheets
}

/// A list of records, or an object that only wraps one, as XML gives.
fn is_table(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(Value::is_object),
        // XML cannot tell a list with one element from a single value, except in our own files.
        Value::Object(map) => {
            map.len() == 1 && map.iter().all(|(k, v)| (v.is_array() && is_table(v)) || (k == ROW && v.is_object()))
        }
        _ => false,
    }
}

fn unwrap_table(value: Value) -> Vec<Value> {
    match value {
        Value::Array(items) => items,
        Value::Object(map) => match map.into_iter().next() {
            Some((_, Value::Array(items))) => items,
            Some((_, single)) => vec![single],
            None => Vec::new(),
        },
        other => vec![other],
    }
}

/// Columns are every key, in the order they first appear.
fn table(name: &str, items: Vec<Value>) -> Sheet {
    if !items.is_empty() && items.iter().all(Value::is_array) {
        let rows = items.into_iter().map(|row| unwrap_table(row).into_iter().map(to_cell).collect()).collect();
        return Sheet { name: name.into(), rows };
    }
    let mut columns: IndexSet<String> = IndexSet::new();
    for item in &items {
        match item {
            Value::Object(map) => {
                for key in map.keys() {
                    if !columns.contains(key.as_str()) {
                        columns.insert(key.clone());
                    }
                }
            }
            _ => {
                columns.insert(VALUE.into());
            }
        }
    }
    let mut rows = vec![columns.iter().map(|c| Cell::Text(c.clone())).collect::<Vec<_>>()];
    for item in items {
        let mut row = vec![Cell::Empty; columns.len()];
        let fields = match item {
            Value::Object(map) => map,
            other => Map::from_iter([(VALUE.to_string(), other)]),
        };
        for (key, value) in fields {
            if let Some(i) = columns.get_index_of(&key) {
                row[i] = to_cell(value);
            }
        }
        rows.push(row);
    }
    if columns.is_empty() {
        rows.clear();
    }
    Sheet { name: name.into(), rows }
}

fn to_cell(value: Value) -> Cell {
    match value {
        Value::Null => Cell::Empty,
        Value::Bool(b) => Cell::Bool(b),
        Value::String(s) if s.is_empty() => Cell::Empty,
        Value::String(s) => Cell::Text(s),
        // Integers a float cannot hold stay as text, digit by digit.
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.abs() < MAX_EXACT || n.is_f64() => Cell::Number(f),
            _ => Cell::Text(n.to_string()),
        },
        nested => Cell::Text(nested.to_string()),
    }
}

/// XML has no types, so numbers are recognised as in a CSV.
pub fn infer_types(sheets: &mut [Sheet]) {
    for sheet in sheets {
        infer::infer(&mut sheet.rows, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn texts(sheet: &Sheet) -> Vec<Vec<String>> {
        sheet.rows.iter().map(|r| r.iter().map(|c| c.text().into_owned()).collect()).collect()
    }

    #[test]
    fn union_of_keys_in_first_seen_order() {
        let sheets = to_sheets(json!([{"b": 1, "a": null}, {"c": {"x": [1, 2]}, "b": 2}]), "t");
        assert_eq!(texts(&sheets[0]), [["b", "a", "c"], ["1", "", ""], ["2", "", r#"{"x":[1,2]}"#]]);
    }

    #[test]
    fn finds_tables_and_keeps_the_rest() {
        let sheets = to_sheets(json!({"clientes": [{"id": 1}], "pedidos": [{"n": 2}], "total": 5}), "libro");
        let names: Vec<_> = sheets.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["clientes", "pedidos", "libro"]);
        assert_eq!(texts(&sheets[2]), [["total"], ["5"]]);
        assert_eq!(texts(&to_sheets(json!({"r": {"item": [{"a": 1}, {"a": 2}]}}), "x")[0]), [["a"], ["1"], ["2"]]);
        assert_eq!(texts(&to_sheets(json!([1, "dos"]), "x")[0]), [["value"], ["1"], ["dos"]]);
        assert_eq!(texts(&to_sheets(json!([["a", "b"], [1, 2]]), "x")[0]), [["a", "b"], ["1", "2"]]);
        for empty in [json!([]), json!({}), json!([{}])] {
            assert_eq!(to_sheets(empty, "x").len(), 1);
        }
        assert_eq!(texts(&to_sheets(json!([{"n": 9007199254740993u64}]), "x")[0])[1], ["9007199254740993"]);
    }

    #[test]
    fn headers_are_named_and_unique() {
        let row = |cells: &[&str]| {
            cells.iter().map(|c| if c.is_empty() { Cell::Empty } else { Cell::Text(c.to_string()) }).collect()
        };
        let sheet =
            Sheet { name: "s".into(), rows: vec![row(&["a", "a", ""]), row(&["1", "2", "3"]), row(&[]), row(&["4"])] };
        let expected = json!([{"a": "1", "a_2": "2", "column_3": "3"}, {"a": "4", "a_2": null, "column_3": null}]);
        assert_eq!(sheets_to_tree(vec![sheet]), expected);
    }
}
