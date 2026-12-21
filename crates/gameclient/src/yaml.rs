//! Minimal YAML parser for localization files (`languages/index.yaml` and `languages/*.yaml`).

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum YamlValue {
    Null,
    Scalar(String),
    Seq(Vec<YamlValue>),
    Map(Vec<(String, YamlValue)>),
}

impl YamlValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Scalar(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        self.as_str()?.trim().parse().ok()
    }

    pub fn as_seq(&self) -> Option<&[YamlValue]> {
        match self {
            Self::Seq(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn as_map(&self) -> Option<&[(String, YamlValue)]> {
        match self {
            Self::Map(m) => Some(m.as_slice()),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&YamlValue> {
        let map = self.as_map()?;
        map.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
}

struct Line<'a> {
    no: usize,
    indent: usize,
    text: &'a str,
}

pub fn parse(input: &str) -> Result<YamlValue, String> {
    let text = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut raw_lines: Vec<(usize, &str)> = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let trimmed_cr = line.strip_suffix('\r').unwrap_or(line);
        raw_lines.push((idx + 1, trimmed_cr));
    }

    let mut lines: Vec<Line<'_>> = Vec::new();
    for &(no, raw) in &raw_lines {
        let indent = raw.bytes().take_while(|&b| b == b' ').count();
        let rest = &raw[indent..];
        if rest.is_empty() || rest.starts_with('#') {
            continue;
        }
        if indent == 0 && (rest == "---" || rest == "...") {
            continue;
        }
        if raw[..indent].contains('\t') {
            return Err(format!("line {no}: tabs are not allowed in indentation"));
        }
        lines.push(Line {
            no,
            indent,
            text: rest,
        });
    }

    if lines.is_empty() {
        return Ok(YamlValue::Null);
    }

    let mut pos = 0;
    let base_indent = lines[0].indent;
    parse_node(&lines, &raw_lines, &mut pos, base_indent)
}

fn parse_node(
    lines: &[Line<'_>],
    raw_lines: &[(usize, &str)],
    pos: &mut usize,
    min_indent: usize,
) -> Result<YamlValue, String> {
    if *pos >= lines.len() || lines[*pos].indent < min_indent {
        return Ok(YamlValue::Null);
    }
    let indent = lines[*pos].indent;
    if is_seq_item(lines[*pos].text) {
        parse_seq(lines, raw_lines, pos, indent)
    } else if split_key_value(lines[*pos].text).is_some() {
        parse_map(lines, raw_lines, pos, indent)
    } else {
        let (val, rest) = parse_scalar(lines[*pos].text, lines[*pos].no)?;
        let rest = strip_comment(rest);
        if !rest.is_empty() {
            return Err(format!(
                "line {}: unexpected trailing tokens '{rest}'",
                lines[*pos].no
            ));
        }
        *pos += 1;
        Ok(YamlValue::Scalar(val))
    }
}

fn parse_seq(
    lines: &[Line<'_>],
    raw_lines: &[(usize, &str)],
    pos: &mut usize,
    seq_indent: usize,
) -> Result<YamlValue, String> {
    let mut items = Vec::new();
    while *pos < lines.len() && lines[*pos].indent == seq_indent && is_seq_item(lines[*pos].text) {
        let line_no = lines[*pos].no;
        let after_dash = lines[*pos].text[1..].trim_start_matches(' ');
        let dash_col = seq_indent + (lines[*pos].text.len() - after_dash.len());
        *pos += 1;

        let item = if after_dash.is_empty() || after_dash.starts_with('#') {
            if *pos < lines.len() && lines[*pos].indent > seq_indent {
                let child_indent = lines[*pos].indent;
                parse_node(lines, raw_lines, pos, child_indent)?
            } else {
                YamlValue::Null
            }
        } else if let Some((first_key, first_val_raw)) = split_key_value(after_dash) {
            let mut entries = Vec::new();
            let first_val =
                parse_value_after_colon(first_val_raw, line_no, lines, raw_lines, pos, dash_col)?;
            entries.push((first_key, first_val));
            while *pos < lines.len() && lines[*pos].indent == dash_col {
                if is_seq_item(lines[*pos].text) {
                    break;
                }
                let (k, v_raw) = split_key_value(lines[*pos].text).ok_or_else(|| {
                    format!(
                        "line {}: expected 'key: value' inside sequence mapping",
                        lines[*pos].no
                    )
                })?;
                let cur_no = lines[*pos].no;
                *pos += 1;
                let v = parse_value_after_colon(v_raw, cur_no, lines, raw_lines, pos, dash_col)?;
                entries.push((k, v));
            }
            YamlValue::Map(entries)
        } else {
            let (val, rest) = parse_scalar(after_dash, line_no)?;
            let rest = strip_comment(rest);
            if !rest.is_empty() {
                return Err(format!("line {line_no}: unexpected trailing '{rest}'"));
            }
            YamlValue::Scalar(val)
        };
        items.push(item);
    }
    Ok(YamlValue::Seq(items))
}

fn parse_map(
    lines: &[Line<'_>],
    raw_lines: &[(usize, &str)],
    pos: &mut usize,
    map_indent: usize,
) -> Result<YamlValue, String> {
    let mut entries = Vec::new();
    while *pos < lines.len() && lines[*pos].indent == map_indent {
        if is_seq_item(lines[*pos].text) {
            break;
        }
        let line_no = lines[*pos].no;
        let (key, val_raw) = split_key_value(lines[*pos].text).ok_or_else(|| {
            format!("line {line_no}: expected 'key: value'")
        })?;
        *pos += 1;
        let val = parse_value_after_colon(val_raw, line_no, lines, raw_lines, pos, map_indent)?;
        entries.push((key, val));
    }
    Ok(YamlValue::Map(entries))
}

fn parse_value_after_colon(
    raw: &str,
    line_no: usize,
    lines: &[Line<'_>],
    raw_lines: &[(usize, &str)],
    pos: &mut usize,
    parent_indent: usize,
) -> Result<YamlValue, String> {
    let trimmed = strip_comment(raw.trim_start_matches(' '));
    if trimmed.is_empty() {
        if *pos < lines.len()
            && (lines[*pos].indent > parent_indent
                || (lines[*pos].indent == parent_indent && is_seq_item(lines[*pos].text)))
        {
            let child_indent = lines[*pos].indent;
            return parse_node(lines, raw_lines, pos, child_indent);
        }
        return Ok(YamlValue::Null);
    }
    if trimmed == "{}" {
        return Ok(YamlValue::Map(Vec::new()));
    }
    if trimmed == "[]" {
        return Ok(YamlValue::Seq(Vec::new()));
    }
    if let Some(folded) = parse_block_scalar_header(trimmed) {
        return Ok(YamlValue::Scalar(parse_block_scalar(
            folded,
            line_no,
            lines,
            raw_lines,
            pos,
            parent_indent,
        )));
    }
    let (scalar, rest) = parse_scalar(raw.trim_start_matches(' '), line_no)?;
    let rest = strip_comment(rest);
    if !rest.is_empty() {
        return Err(format!("line {line_no}: unexpected trailing '{rest}'"));
    }
    Ok(YamlValue::Scalar(scalar))
}

#[derive(Clone, Copy)]
struct BlockScalarHeader {
    folded: bool,
    chomp: i8, // -1 strip, 0 clip, 1 keep
}

fn parse_block_scalar_header(s: &str) -> Option<BlockScalarHeader> {
    let mut chars = s.chars();
    let folded = match chars.next()? {
        '|' => false,
        '>' => true,
        _ => return None,
    };
    let mut chomp = 0i8;
    for c in chars {
        match c {
            '-' => chomp = -1,
            '+' => chomp = 1,
            '0'..='9' => {}
            _ => return None,
        }
    }
    Some(BlockScalarHeader { folded, chomp })
}

fn parse_block_scalar(
    header: BlockScalarHeader,
    header_line_no: usize,
    lines: &[Line<'_>],
    raw_lines: &[(usize, &str)],
    pos: &mut usize,
    parent_indent: usize,
) -> String {
    let mut block_indent = None;
    let mut collected: Vec<String> = Vec::new();
    let mut last_line_no = header_line_no;

    for &(no, raw) in raw_lines.iter().skip(header_line_no) {
        let indent = raw.bytes().take_while(|&b| b == b' ').count();
        let rest = &raw[indent..];
        if rest.is_empty() {
            collected.push(String::new());
            last_line_no = no;
            continue;
        }
        let target_indent = match block_indent {
            Some(bi) => bi,
            None => {
                if indent <= parent_indent {
                    break;
                }
                block_indent = Some(indent);
                indent
            }
        };
        if indent < target_indent {
            break;
        }
        collected.push(raw[target_indent..].to_owned());
        last_line_no = no;
    }

    while *pos < lines.len() && lines[*pos].no <= last_line_no {
        *pos += 1;
    }

    while collected.last().is_some_and(String::is_empty) && header.chomp != 1 {
        collected.pop();
        if header.chomp == -1 {
            continue;
        }
        break;
    }

    let mut out = if header.folded {
        collected.join(" ")
    } else {
        collected.join("\n")
    };
    if header.chomp >= 0 && !out.is_empty() {
        out.push('\n');
    }
    out
}

fn is_seq_item(text: &str) -> bool {
    text == "-" || text.starts_with("- ")
}

fn strip_comment(s: &str) -> &str {
    let trimmed = s.trim_start_matches(' ');
    if trimmed.starts_with('#') {
        ""
    } else {
        trimmed.trim_end_matches(' ')
    }
}

fn split_key_value(text: &str) -> Option<(String, &str)> {
    let bytes = text.as_bytes();
    if bytes.first() == Some(&b'"') {
        let (key, rest) = parse_double_quoted(text, 0).ok()?;
        let rest = rest.trim_start_matches(' ');
        let after = rest.strip_prefix(':')?;
        if after.is_empty() || after.starts_with(' ') || after.starts_with('#') {
            return Some((key, after));
        }
        return None;
    }
    if bytes.first() == Some(&b'\'') {
        let (key, rest) = parse_single_quoted(text, 0).ok()?;
        let rest = rest.trim_start_matches(' ');
        let after = rest.strip_prefix(':')?;
        if after.is_empty() || after.starts_with(' ') || after.starts_with('#') {
            return Some((key, after));
        }
        return None;
    }
    for (i, b) in bytes.iter().enumerate() {
        if *b == b':' {
            let after = &text[i + 1..];
            if after.is_empty() || after.starts_with(' ') || after.starts_with('#') {
                let key = text[..i].trim_end_matches(' ').to_owned();
                return Some((key, after));
            }
        } else if *b == b'#' && i > 0 && bytes[i - 1] == b' ' {
            return None;
        }
    }
    None
}

fn parse_scalar(text: &str, line_no: usize) -> Result<(String, &str), String> {
    if text.starts_with('"') {
        parse_double_quoted(text, line_no)
    } else if text.starts_with('\'') {
        parse_single_quoted(text, line_no)
    } else {
        let bytes = text.as_bytes();
        let mut end = bytes.len();
        for i in 0..bytes.len() {
            if bytes[i] == b'#' && (i == 0 || bytes[i - 1] == b' ') {
                end = i;
                break;
            }
        }
        Ok((text[..end].trim_end_matches(' ').to_owned(), &text[end..]))
    }
}

fn parse_single_quoted(text: &str, line_no: usize) -> Result<(String, &str), String> {
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut i = 1;
    while i < bytes.len() {
        if bytes[i] == b'\'' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                out.push('\'');
                i += 2;
                continue;
            }
            return Ok((out, &text[i + 1..]));
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    Err(format!("line {line_no}: unterminated single-quoted string"))
}

fn parse_double_quoted(text: &str, line_no: usize) -> Result<(String, &str), String> {
    let mut out = String::new();
    let mut chars = text[1..].char_indices();
    while let Some((idx, ch)) = chars.next() {
        if ch == '"' {
            return Ok((out, &text[1 + idx + 1..]));
        }
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let Some((_, esc)) = chars.next() else {
            return Err(format!("line {line_no}: trailing backslash in string"));
        };
        match esc {
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            '/' => out.push('/'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '0' => out.push('\0'),
            'b' => out.push('\x08'),
            'f' => out.push('\x0c'),
            'x' => out.push(read_hex_escape(&mut chars, 2, line_no)?),
            'u' => out.push(read_hex_escape(&mut chars, 4, line_no)?),
            'U' => out.push(read_hex_escape(&mut chars, 8, line_no)?),
            other => {
                return Err(format!("line {line_no}: unsupported escape '\\{other}'"));
            }
        }
    }
    Err(format!("line {line_no}: unterminated double-quoted string"))
}

fn read_hex_escape(
    chars: &mut std::str::CharIndices<'_>,
    digits: usize,
    line_no: usize,
) -> Result<char, String> {
    let mut code = 0u32;
    for _ in 0..digits {
        let Some((_, c)) = chars.next() else {
            return Err(format!("line {line_no}: truncated hex escape"));
        };
        let d = c
            .to_digit(16)
            .ok_or_else(|| format!("line {line_no}: invalid hex digit '{c}'"))?;
        code = (code << 4) | d;
    }
    char::from_u32(code).ok_or_else(|| format!("line {line_no}: invalid unicode scalar {code:#x}"))
}
