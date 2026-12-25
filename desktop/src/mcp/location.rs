use crate::code::{Function, Line};
use serde_json::{json, Value};
#[derive(Default)]
pub struct Code {
    functions: Vec<Function>,
    lines: Vec<Line>,
    warning: String,
}

fn address(v: &Value) -> Option<u32> {
    if let Some(n) = v.as_u64() {
        return n.try_into().ok();
    }
    let s = v.as_str()?.trim();
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => s.parse().ok(),
    }
}
impl Code {
    pub fn load(&mut self, file: &object::File<'_>) {
        match crate::code::parse(file) {
            Ok((functions, lines)) => {
                self.functions = functions;
                self.lines = lines;
                self.sort();
            }
            Err(e) => self.warning = e.to_string(),
        }
    }
    fn sort(&mut self) {
        self.functions
            .sort_by_key(|(addr, size, name)| (*addr, std::cmp::Reverse(*size), name.len()));
        self.functions.dedup_by_key(|row| row.0);
        self.lines.sort_by_key(|row| row.0);
    }
    pub(crate) fn resolve(&self, addr: u64) -> Value {
        let pc = addr & !1;
        let mut name = "";
        let mut offset = 0;
        let mut path = "";
        let mut line = 0;
        let mut text = format!("0x{addr:08X}");
        let pos = self.functions.partition_point(|r| r.0 <= pc);
        if pc > 0 && pos > 0 {
            let (start, size, n) = &self.functions[pos - 1];
            if pc - start < if *size == 0 { 4096 } else { *size } {
                name = n;
                offset = pc - start;
                text.push_str(&format!(" -> {name}()"));
                if offset > 0 {
                    text.push_str(&format!(" + 0x{offset:X}"));
                }
            }
        }
        let pos = self.lines.partition_point(|r| r.0 <= pc);
        if pc > 0 && pos > 0 {
            let (start, file, num) = &self.lines[pos - 1];
            if !file.is_empty() && *num > 0 && pc - start < 4096 {
                path = file;
                line = *num;
                let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
                text.push_str(&if name.is_empty() {
                    format!(" -> {base}:{line}")
                } else {
                    format!("  ({base}:{line})")
                });
            }
        }
        json!({"addr":format!("0x{addr:08X}"),"function":name,"offset":offset,"file":path,"line":line,"formatted":text})
    }
    pub fn query(&self, data: &Value, a: &Value) -> Result<Value, &'static str> {
        let mut out = json!({"ok":true,"elf_path":data["profile"]["target"]["elf"],"warning":data["warning"]});
        if !self.warning.is_empty() {
            out["warning"] = json!(self.warning);
        }
        let var = a["var_name"].as_str().unwrap_or("").trim();
        let func = a["func_name"].as_str().unwrap_or("").trim().to_lowercase();
        let raw = a.get("addr").or_else(|| a.get("address"));
        if raw.is_none() && var.is_empty() && func.is_empty() {
            return Err("expected addr, func_name or var_name");
        }
        if let Some(v) = raw {
            let loc = self.resolve(address(v).ok_or("expected 32-bit address")? as u64);
            out["location"] = loc.clone();
            out["address_location"] = loc;
        }
        if !func.is_empty() {
            let hits:Vec<_>=self.functions.iter().filter(|f|f.2.to_lowercase().contains(&func)).take(20).map(|(addr,size,name)|{
                let loc=self.resolve(*addr);
                json!({"name":name,"addr":loc["addr"],"end":format!("0x{:08X}",addr.saturating_add(*size)),"file":loc["file"],"line":loc["line"]})
            }).collect();
            out["functions"] = json!(hits);
        }
        if !var.is_empty() {
            let mut rows = data["symbols"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| s["name"] == var || s["watch_name"] == var);
            let Some(row) = rows.next() else {
                return Ok(json!({"ok":false,"error":"SYMBOL_NOT_FOUND"}));
            };
            if rows.next().is_some() {
                return Ok(
                    json!({"ok":false,"error":"AMBIGUOUS_SYMBOL","hint":"use watch_name from ld_search_symbols"}),
                );
            }
            out["var"] = super::symbol(row);
        }
        Ok(out)
    }
}

#[test]
fn thumb_ranges_aliases_and_line_end() {
    let mut c = Code {
        functions: vec![
            (16, 0, "alias".into()),
            (16, 8, "foo".into()),
            (16, 8, "longer".into()),
            (32, 0, "end".into()),
        ],
        lines: vec![(16, "src/x.c".into(), 3), (20, String::new(), 0)],
        ..Default::default()
    };
    c.sort();
    assert_eq!(
        c.resolve(19)["formatted"],
        "0x00000013 -> foo() + 0x2  (x.c:3)"
    );
    assert_eq!(c.resolve(20)["line"], 0);
    assert_eq!(c.resolve(24)["function"], "");
    assert_eq!(c.resolve(4128)["function"], "");
    assert_eq!(address(&json!("0X13")), Some(19));
    assert_eq!(address(&json!("0x100000000")), None);
    assert_eq!(address(&json!(-1)), None);
}
