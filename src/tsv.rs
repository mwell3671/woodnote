use std::fs;
use std::io::Write;
use std::path::Path;

pub fn encode_field(value: &str) -> String {
    if value.contains(['\t', '\n', '\r', '"']) || value.starts_with(' ') || value.ends_with(' ') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

pub fn encode_row(fields: &[String]) -> String {
    let mut out = String::new();
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            out.push('\t');
        }
        out.push_str(&encode_field(field));
    }
    out.push_str("\r\n");
    out
}

pub fn parse_tsv(text: &str) -> Result<Vec<Vec<String>>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = text.chars().peekable();
    let mut in_quotes = false;
    let mut at_field_start = true;
    let mut row_has_data = false;

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
                field.push('\n');
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' if at_field_start => {
                in_quotes = true;
                at_field_start = false;
                row_has_data = true;
            }
            '\t' => {
                row.push(std::mem::take(&mut field));
                at_field_start = true;
                row_has_data = true;
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                if row_has_data || !field.is_empty() {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                row_has_data = false;
                at_field_start = true;
            }
            '\n' => {
                if row_has_data || !field.is_empty() {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                row_has_data = false;
                at_field_start = true;
            }
            _ => {
                field.push(ch);
                at_field_start = false;
                row_has_data = true;
            }
        }
    }
    if in_quotes {
        return Err("unterminated quoted field".into());
    }
    if row_has_data || !field.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

pub fn read_tsv(path: &Path) -> Result<Vec<Vec<String>>, String> {
    let bytes = fs::read(path).map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
    let text =
        String::from_utf8(bytes).map_err(|e| format!("{} 不是合法 UTF-8：{e}", path.display()))?;
    parse_tsv(&text)
}

fn backup_path(path: &Path) -> std::path::PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    path.with_file_name(name)
}

pub fn write_tsv_atomic(
    path: &Path,
    rows: &[Vec<String>],
    keep_backup: bool,
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("创建目录 {} 失败：{e}", parent.display()))?;
    }
    let mut data = Vec::with_capacity(4096);
    data.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    for row in rows {
        data.extend_from_slice(encode_row(row).as_bytes());
    }
    if keep_backup && path.exists() {
        let backup = backup_path(path);
        fs::copy(path, &backup)
            .map_err(|e| format!("备份 {} 到 {} 失败：{e}", path.display(), backup.display()))?;
    }
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(tmp_name);
    {
        let mut f =
            fs::File::create(&tmp).map_err(|e| format!("创建 {} 失败：{e}", tmp.display()))?;
        f.write_all(&data)
            .map_err(|e| format!("写入 {} 失败：{e}", tmp.display()))?;
        f.sync_all()
            .map_err(|e| format!("刷盘 {} 失败：{e}", tmp.display()))?;
    }
    fs::rename(&tmp, path).map_err(|e| format!("替换 {} 失败：{e}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_fields_round_trip_with_tabs_newlines_quotes_and_spaces() {
        let rows = vec![
            vec!["名称".into(), "备注".into(), "空".into()],
            vec![
                "Visual Studio".into(),
                "第一行\t带制表符\n第二行 \"引号\"".into(),
                " 前后有空格 ".into(),
            ],
            vec!["".into(), "\"整段引号\"".into(), "".into()],
        ];
        let mut text = String::new();
        for r in &rows {
            text.push_str(&encode_row(r));
        }
        let back = parse_tsv(&text).unwrap();
        assert_eq!(back, rows);
    }

    #[test]
    fn bom_and_crlf_are_accepted() {
        let text = "\u{feff}a\tb\r\n1\t2\r\n";
        let rows = parse_tsv(text).unwrap();
        assert_eq!(rows, vec![vec!["a", "b"], vec!["1", "2"]]);
    }

    #[test]
    fn unterminated_quote_is_error() {
        assert!(parse_tsv("a\t\"oops\n").is_err());
    }
}
