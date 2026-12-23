//! Parse ELF and DWARF without holding the GIL. All addresses and DIE offsets
//! come from the same byte snapshot, even when a linker replaces the file.
use crate::dwarf::{index_types, read_dwarf, source_path, Index};
use object::{elf, Object, ObjectSection, ObjectSymbol, SectionFlags, SymbolFlags};
use pyo3::{exceptions::PyValueError, prelude::*};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
use crate::symbols::Symbol;
type Function = (u64, u64, String);
type Line = (u64, String, u64);

fn read_elf<T: Send>(
    py: Python<'_>,
    path: PathBuf,
    parse: impl FnOnce(&object::File<'_>) -> Result<T> + Send,
) -> PyResult<T> {
    py.detach(move || {
        let bytes = std::fs::read(path)?;
        let file = object::File::parse(&*bytes)?;
        if file.format() != object::BinaryFormat::Elf {
            return Err("expected ELF".into());
        }
        parse(&file)
    })
    .map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
fn elf_symbols(py: Python<'_>, path: PathBuf) -> PyResult<Vec<Symbol>> {
    read_elf(py, path, |file| crate::symbols::parse(file, false))
}

#[pyfunction]
fn elf_code(py: Python<'_>, path: PathBuf) -> PyResult<(Vec<Function>, Vec<Line>)> {
    read_elf(py, path, |file| {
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
    })
}

#[pyfunction]
fn elf_types(py: Python<'_>, path: PathBuf) -> PyResult<Index> {
    read_elf(py, path, |file| {
        read_dwarf(file, |dwarf| index_types(dwarf, |_, _| {}))
    })
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(elf_symbols, m)?)?;
    m.add_function(wrap_pyfunction!(elf_types, m)?)?;
    m.add_function(wrap_pyfunction!(elf_code, m)?)?;
    Ok(())
}
