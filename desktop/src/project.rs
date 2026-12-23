use crate::symbols;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn variables(path: &Path) -> Result<Vec<Value>> {
    let bytes = std::fs::read(path)?;
    let file = object::File::parse(bytes.as_slice())?;
    if file.format() != object::BinaryFormat::Elf {
        return Err("expected ELF".into());
    }
    let mut rows = symbols::parse(&file)?;
    rows.sort_unstable();
    Ok(rows
        .into_iter()
        .map(|(name, addr, size, binding)| {
            json!({
                "name":name,"addr":format!("0x{addr:08X}"),"size":size,"binding":binding
            })
        })
        .collect())
}

fn resolve(base: &Path, raw: &str) -> PathBuf {
    if let (Some(home), Some(rest)) = (std::env::var_os("HOME"), raw.strip_prefix("~/")) {
        return PathBuf::from(home).join(rest);
    }
    base.join(raw)
}

pub fn load(path: &Path) -> Result<String> {
    let mut data: Value = if is_elf(path) {
        json!({"target":{"elf":std::fs::canonicalize(path)?}})
    } else {
        serde_json::from_reader(std::fs::File::open(path)?)?
    };
    if !data.is_object()
        || !(data.get("target").is_some()
            || ((data["format"].is_null() || data["format"] == "live-debug-project")
                && (data.get("watch").is_some() || data.get("windows").is_some())))
    {
        return Err("invalid LiveDebug project".into());
    }
    for key in ["watch", "windows"] {
        if data[key].is_null() {
            data[key] = json!([]);
        }
        if !data[key].is_array() {
            return Err(format!("invalid {key}").into());
        }
    }
    if !data["name"].is_string() {
        data["name"] = json!(path.file_stem().unwrap_or_default().to_string_lossy());
    }
    let raw = data["target"]["elf"].as_str().unwrap_or("").trim();
    let mut warning = String::new();
    let rows = if raw.is_empty() {
        vec![]
    } else {
        let elf = resolve(path.parent().unwrap_or(Path::new(".")), raw);
        match variables(&elf) {
            Ok(rows) => rows,
            Err(e) => {
                warning = format!("{} · {e}", elf.display());
                vec![]
            }
        }
    };
    Ok(json!({"profile":data,"symbols":rows,"warning":warning}).to_string())
}

pub fn is_elf(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("elf") || s.eq_ignore_ascii_case("axf"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relative_and_absolute_elf() {
        assert_eq!(resolve(Path::new("/a"), "b.elf"), Path::new("/a/b.elf"));
        assert_eq!(resolve(Path::new("/a"), "/b.elf"), Path::new("/b.elf"));
    }
    #[test]
    fn project_validation_and_missing_elf() {
        let p = std::env::temp_dir().join(format!("ld-{}-test.livedebug", std::process::id()));
        let mut f = std::fs::File::create_new(&p).unwrap();
        use std::io::Write;
        f.write_all(b"{}").unwrap();
        assert!(load(&p).is_err());
        std::fs::write(
            &p,
            br#"{"target":{"elf":"missing.elf"},"watch":[{"name":"x"}]}"#,
        )
        .unwrap();
        let v: Value = serde_json::from_str(&load(&p).unwrap()).unwrap();
        std::fs::remove_file(p).unwrap();
        assert_eq!(v["profile"]["watch"][0]["name"], "x");
        assert!(!v["warning"].as_str().unwrap().is_empty());
    }
}
