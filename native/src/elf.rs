//! Parse ELF and DWARF without holding the GIL. All addresses and DIE offsets
//! come from the same byte snapshot, even when a linker replaces the file.
use crate::code::{Function, Line};
use crate::dwarf::{index_types, read_dwarf, Index};
use pyo3::{exceptions::PyValueError, prelude::*};
use std::path::PathBuf;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
use crate::symbols::Symbol;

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
    read_elf(py, path, crate::code::parse)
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
