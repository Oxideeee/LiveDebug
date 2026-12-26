use crate::dwarf::{read_dwarf, source_path};
use object::{elf, Object, ObjectSection, ObjectSymbol, SectionFlags, SymbolFlags};
use std::collections::{HashMap, HashSet};
pub type Function = (u64, u64, String);
pub type Line = (u64, String, u64);
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub fn parse(file: &object::File<'_>) -> Result<(Vec<Function>, Vec<Line>)> {
    let executable: HashSet<_> = file
        .sections()
        .filter(|s| match s.flags() {
            SectionFlags::Elf { sh_flags } => sh_flags & u64::from(elf::SHF_EXECINSTR) != 0,
            _ => false,
        })
        .map(|s| s.index())
        .collect();
    let mut functions = Vec::new();
    for symbol in file.symbols().chain(file.dynamic_symbols()) {
        let SymbolFlags::Elf { st_info, .. } = symbol.flags() else {
            continue;
        };
        if !matches!(st_info & 0x0f, elf::STT_FUNC | elf::STT_NOTYPE)
            || !symbol
                .section_index()
                .is_some_and(|i| executable.contains(&i))
        {
            continue;
        }
        let addr = symbol.address() & !1;
        let name = symbol.name()?;
        if addr != 0 && !name.is_empty() && !name.starts_with('$') {
            functions.push((addr, symbol.size(), name.to_owned()));
        }
    }
    let lines = read_dwarf(file, |dwarf| {
        let mut lines = Vec::new();
        let mut units = dwarf.units();
        while let Some(header) = units.next()? {
            let unit = dwarf.unit(header)?;
            let Some(program) = unit.line_program.clone() else {
                continue;
            };
            let mut paths = HashMap::new();
            let mut rows = program.rows();
            while let Some((hdr, row)) = rows.next_row()? {
                let pc = row.address() & !1;
                if row.end_sequence() {
                    lines.push((pc, String::new(), 0));
                } else if let Some(n) = row.line() {
                    let idx = row.file_index();
                    if let std::collections::hash_map::Entry::Vacant(e) = paths.entry(idx) {
                        e.insert(source_path(dwarf, &unit, hdr, idx)?);
                    }
                    if !paths[&idx].is_empty() {
                        lines.push((pc, paths[&idx].clone(), n.get()));
                    }
                }
            }
        }
        Ok(lines)
    })?;
    Ok((functions, lines))
}
