//! Bounded, static DWARF expansion. Never follow target pointers.
use crate::dwarf::{self, Index, Layout};
use serde_json::{json, Value};

fn attr(node: &Layout, key: &str) -> Option<u64> {
    node.2.iter().find(|v| v.0 == key)?.1.try_into().ok()
}
fn target(node: &Layout) -> Option<usize> {
    attr(node, "DW_AT_type")?.try_into().ok()
}

struct Types(Index);
impl Types {
    fn resolve(&self, mut id: usize) -> Option<&Layout> {
        for _ in 0..32 {
            let node = self.0 .0.get(&id)?;
            match node.0 {
                "DW_TAG_const_type"
                | "DW_TAG_typedef"
                | "DW_TAG_volatile_type"
                | "DW_TAG_restrict_type"
                | "DW_TAG_atomic_type" => id = target(node)?,
                _ => return Some(node),
            }
        }
        None
    }
    fn size(&self, id: usize, depth: u8) -> Option<u64> {
        let node = self.resolve(id)?;
        if node.0 != "DW_TAG_array_type" {
            return attr(node, "DW_AT_byte_size");
        }
        if depth == 0 || node.3.is_empty() {
            return None;
        }
        let mut n = self.size(target(node)?, depth - 1)?;
        for key in &node.3 {
            let dim = self.0 .0.get(key)?;
            let count = attr(dim, "DW_AT_count")
                .or_else(|| attr(dim, "DW_AT_upper_bound")?.checked_add(1))?;
            n = n.checked_mul(count)?;
        }
        Some(n)
    }
    fn expand(&self, id: usize, name: &str, addr: u64, depth: u8, rows: &mut Vec<Value>) {
        if depth > 8 || rows.len() >= 512 {
            return;
        }
        let Some(node) = self.resolve(id) else { return };
        let Some(size) = self
            .size(id, 8)
            .filter(|&n| n > 0 && addr.checked_add(n).is_some())
        else {
            return;
        };
        let dtype = match node.0 {
            "DW_TAG_base_type" => match attr(node, "DW_AT_encoding") {
                Some(4) if matches!(size, 4 | 8) => format!("f{}", size * 8),
                Some(5 | 6) if size <= 4 => format!("i{}", size * 8),
                Some(2 | 7 | 8) if size <= 4 => format!("u{}", size * 8),
                _ => node.1.clone(),
            },
            "DW_TAG_array_type" => "array".into(),
            "DW_TAG_pointer_type" => "ptr".into(),
            "DW_TAG_enumeration_type" => "enum".into(),
            "DW_TAG_union_type" => "union".into(),
            "DW_TAG_structure_type" | "DW_TAG_class_type" => "struct".into(),
            _ => return,
        };
        let index = rows.len();
        rows.push(json!({"name":name,"addr":format!("0x{addr:08X}"),"size":size,"dtype":dtype,"member":depth>0}));
        if dtype == "array" {
            let Some(elem) = target(node) else { return };
            let Some(stride) = self.size(elem, 8).filter(|n| *n > 0) else {
                return;
            };
            rows[index]["count"] = json!(size / stride);
            if let Some(base) = self.resolve(elem) {
                if base.0 == "DW_TAG_base_type" {
                    let mut sample = Vec::new();
                    self.expand(elem, name, addr, 0, &mut sample);
                    if let Some(v) = sample.first() {
                        rows[index]["dtype"] = v["dtype"].clone();
                    }
                }
            }
            if node.3.len() == 1 {
                for i in 0..(size / stride).min(64) {
                    if rows.len() >= 512 {
                        break;
                    }
                    self.expand(
                        elem,
                        &format!("{name}[{i}]"),
                        addr + i * stride,
                        depth + 1,
                        rows,
                    );
                }
            }
        } else if matches!(dtype.as_str(), "struct" | "union") {
            for key in &node.3 {
                if rows.len() >= 512 {
                    break;
                }
                let Some(member) = self.0 .0.get(key) else {
                    continue;
                };
                if member.1.is_empty() || attr(member, "DW_AT_bit_size").is_some() {
                    continue;
                }
                let Some(offset) =
                    attr(member, "DW_AT_data_member_location").or((dtype == "union").then_some(0))
                else {
                    continue;
                };
                let Some(child) = target(member) else {
                    continue;
                };
                if self
                    .size(child, 8)
                    .and_then(|n| n.checked_add(offset))
                    .is_some_and(|end| end <= size)
                {
                    self.expand(
                        child,
                        &format!("{name}.{}", member.1),
                        addr + offset,
                        depth + 1,
                        rows,
                    );
                }
            }
        }
    }
}

pub fn enrich(
    file: &object::File<'_>,
    rows: &mut Vec<Value>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut locations = std::collections::HashMap::new();
    let types = Types(dwarf::read_dwarf(file, |d| {
        dwarf::index_types(d, |index, addr| {
            locations.insert(index, addr);
        })
    })?);
    let mut by_name = std::collections::HashMap::new();
    let mut by_addr = std::collections::HashMap::new();
    for (i, (name, ..)) in types.0 .1.iter().enumerate() {
        if let Some(&addr) = locations.get(&i) {
            by_addr.entry(addr).or_insert_with(Vec::new).push(i);
        } else {
            by_name
                .entry(name.as_str())
                .or_insert_with(Vec::new)
                .push(i);
        }
    }
    let mut children = Vec::new();
    for row in rows.iter_mut() {
        let name = row["name"].as_str().unwrap_or_default();
        let size = row["size"].as_u64().unwrap_or_default();
        let addr = u64::from_str_radix(
            row["addr"]
                .as_str()
                .unwrap_or_default()
                .trim_start_matches("0x"),
            16,
        )?;
        let local = row["binding"] == "STB_LOCAL";
        let matches = by_addr.get(&addr).into_iter().flatten();
        let fallback = by_name.get(name).into_iter().flatten().filter(|_| !local);
        for &i in matches.chain(fallback) {
            let (var, id, src, line, dir) = &types.0 .1[i];
            if (var != name
                && !(local
                    && name.strip_prefix(var).is_some_and(|suffix| {
                        suffix.starts_with('.') && suffix[1..].parse::<u32>().is_ok()
                    })))
                || types.size(*id, 8) != Some(size)
            {
                continue;
            }
            let mut fields = Vec::new();
            types.expand(*id, name, addr, 0, &mut fields);
            if fields.is_empty() {
                continue;
            }
            let path = if src.is_empty() {
                String::new()
            } else {
                std::path::Path::new(dir)
                    .join(src)
                    .to_string_lossy()
                    .into_owned()
            };
            let root = fields.remove(0);
            if root["count"].is_number() {
                row["count"] = root["count"].clone();
            }
            let dtype = root["dtype"].clone();
            row["dtype"] = dtype;
            if !path.is_empty() {
                row["decl_file"] = json!(path);
                row["decl_line"] = json!(line);
            }
            for mut field in fields
                .into_iter()
                .take(20000usize.saturating_sub(children.len()))
            {
                field["binding"] = row["binding"].clone();
                field["decl_file"] = row["decl_file"].clone();
                field["decl_line"] = row["decl_line"].clone();
                children.push(field);
            }
            break;
        }
    }
    rows.extend(children);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checked_member_and_array_offsets() {
        let types = Types((
            [
                (
                    1,
                    (
                        "DW_TAG_structure_type",
                        "".into(),
                        vec![("DW_AT_byte_size", 12)],
                        vec![2, 6, 7],
                    ),
                ),
                (
                    2,
                    (
                        "DW_TAG_member",
                        "q".into(),
                        vec![("DW_AT_type", 3), ("DW_AT_data_member_location", 4)],
                        vec![],
                    ),
                ),
                (
                    3,
                    (
                        "DW_TAG_array_type",
                        "".into(),
                        vec![("DW_AT_type", 4)],
                        vec![5],
                    ),
                ),
                (
                    4,
                    (
                        "DW_TAG_base_type",
                        "float".into(),
                        vec![("DW_AT_byte_size", 4), ("DW_AT_encoding", 4)],
                        vec![],
                    ),
                ),
                (
                    5,
                    (
                        "DW_TAG_subrange_type",
                        "".into(),
                        vec![("DW_AT_upper_bound", 1)],
                        vec![],
                    ),
                ),
                (
                    6,
                    (
                        "DW_TAG_member",
                        "bad".into(),
                        vec![("DW_AT_type", 3), ("DW_AT_data_member_location", 8)],
                        vec![],
                    ),
                ),
                (
                    7,
                    (
                        "DW_TAG_member",
                        "bits".into(),
                        vec![
                            ("DW_AT_type", 4),
                            ("DW_AT_bit_size", 2),
                            ("DW_AT_data_member_location", 0),
                        ],
                        vec![],
                    ),
                ),
                (
                    8,
                    (
                        "DW_TAG_typedef",
                        "loop".into(),
                        vec![("DW_AT_type", 8)],
                        vec![],
                    ),
                ),
            ]
            .into(),
            vec![],
        ));
        assert!(types.resolve(8).is_none());
        let mut rows = vec![];
        types.expand(1, "imu", 0x20000000, 0, &mut rows);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[3]["addr"], "0x20000008");
        assert_eq!(rows[3]["name"], "imu.q[1]");
        assert_eq!(rows[1]["dtype"], "f32");
    }

    #[test]
    #[ignore = "requires an existing project with resolved ELF and typed watches"]
    fn compare_saved_watches() {
        let path = std::env::var("LIVEDEBUG_TEST_PROJECT").unwrap();
        let snapshot = crate::project::load(std::path::Path::new(&path)).unwrap();
        let data: Value = serde_json::from_str(&snapshot).unwrap();
        let watches = data["profile"]["watch"].as_array().unwrap();
        assert!(!watches.is_empty());
        for w in watches {
            let r = data["symbols"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["name"] == w["name"])
                .unwrap();
            assert_eq!(r["addr"], format!("0x{:08X}", w["addr"].as_u64().unwrap()));
            assert_eq!(r["dtype"], w["dtype"]);
            assert_eq!(r["size"], w["size"]);
        }
    }
}
