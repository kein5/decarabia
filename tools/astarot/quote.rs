pub fn quoted(value: &str) -> String {
    use std::fmt::Write;
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => write!(out, "\\u{:04X}", c as u32).unwrap(),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}
