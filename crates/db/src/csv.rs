//! CSV as `psql --csv` and `sqlite3 -csv` write it, both told to write
//! NULL as an unquoted `\N`.

/// The rows of `text`; quoted fields may hold commas, quotes and newlines.
pub(crate) fn parse(text: &str) -> Vec<Vec<Option<String>>> {
    let mut rows = Vec::new();
    let mut row: Vec<Option<String>> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut was_quoted = false;
    let mut chars = text.chars().peekable();
    let end = |field: &mut String, was_quoted: &mut bool| {
        let value = std::mem::take(field);
        let null = !*was_quoted && value == "\\N";
        *was_quoted = false;
        (!null).then_some(value)
    };
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' => {
                quoted = true;
                was_quoted = true;
            }
            ',' => row.push(end(&mut field, &mut was_quoted)),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' => {
                row.push(end(&mut field, &mut was_quoted));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || was_quoted || !row.is_empty() {
        row.push(end(&mut field, &mut was_quoted));
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_commas_newlines_and_nulls() {
        let rows = parse("id,note\n1,\"a, \"\"b\"\"\nc\"\n2,\\N\n3,\"\"\n4,\n");
        let s = |v: &str| Some(v.to_owned());
        assert_eq!(
            rows,
            vec![
                vec![s("id"), s("note")],
                vec![s("1"), s("a, \"b\"\nc")],
                vec![s("2"), None],
                vec![s("3"), s("")],
                vec![s("4"), s("")],
            ]
        );
        assert!(parse("").is_empty());
    }
}
