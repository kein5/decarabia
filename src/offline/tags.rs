//! Snapshot metadata follows a generation. Personal labels follow a package.
use super::*;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

pub(super) struct Tag {
    pub package: String,
    pub kind: String,
    pub value: String,
    pub source: String,
}
pub(super) fn index(conn: &Connection, generation: &str, tags: &[Tag]) -> Result<()> {
    for t in tags {
        conn.execute(
            "INSERT OR IGNORE INTO metadata VALUES(?,?,?,?,?)",
            params![generation, t.package, t.kind, t.value, t.source],
        )?;
    }
    Ok(())
}

pub fn tag(package: &str, value: &str, add: bool) -> Result<()> {
    package.parse::<PackageId>()?;
    if value.trim().is_empty() || value.chars().any(char::is_control) {
        return Err("invalid user tag".into());
    }
    let conn = registry::connect(&store::root()?)?;
    if add {
        conn.execute(
            "INSERT OR IGNORE INTO user_tags SELECT package,?2 FROM current WHERE package=?1",
            [package, value],
        )?;
        if !conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM current WHERE package=?)",
            [package],
            |r| r.get::<_, bool>(0),
        )? {
            return Err("unknown package".into());
        }
    } else {
        conn.execute(
            "DELETE FROM user_tags WHERE package=? AND value=?",
            [package, value],
        )?;
    }
    Ok(())
}

pub fn filtered(filters: &[&str]) -> Result<String> {
    let mut groups = BTreeMap::<&str, Vec<&str>>::new();
    for pair in filters.chunks(2) {
        let [kind, val] = pair else {
            return Err("missing filter value".into());
        };
        let axis = match *kind {
            "--task" => "task",
            "--language" => "language",
            "--tag" => "user",
            "--hub-tag" => "hub",
            _ => return Err("invalid filter".into()),
        };
        groups.entry(axis).or_default().push(val);
    }
    let conn = registry::connect(&store::root()?)?;
    let mut stmt=conn.prepare("SELECT package,version,variant,generation,kind,value,source FROM current JOIN packages USING(package,generation)
 LEFT JOIN (SELECT * FROM metadata UNION ALL SELECT generation,package,'user',value,'' FROM current JOIN user_tags USING(package))
 USING(package,generation) ORDER BY package,kind,value,source")?;
    let mut rows = stmt.query([])?;
    let mut entries = BTreeMap::<String, Vec<(String, String, String)>>::new();
    while let Some(row) = rows.next()? {
        let key = (0..4)
            .map(|i| row.get::<_, String>(i))
            .collect::<rusqlite::Result<Vec<_>>>()?
            .join(" ");
        let tags = entries.entry(key).or_default();
        if let Some(kind) = row.get::<_, Option<String>>(4)? {
            tags.push((kind, row.get(5)?, row.get(6)?))
        }
    }
    let mut out = vec![];
    for (line, tags) in entries {
        if groups.iter().all(|(k, vs)| {
            tags.iter()
                .any(|(kind, v, _)| kind == k && vs.contains(&v.as_str()))
        }) {
            let labels = tags
                .iter()
                .map(|(k, v, s)| {
                    format!(
                        "{k}={v:?}{}",
                        if s.is_empty() {
                            String::new()
                        } else {
                            format!("@{s}")
                        }
                    )
                })
                .collect::<Vec<_>>();
            out.push(
                format!("{} {}", line, labels.join(" "))
                    .trim_end()
                    .to_string(),
            );
        }
    }
    Ok(out.join("\n"))
}
