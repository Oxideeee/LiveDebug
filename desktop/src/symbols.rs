use object::{elf, Object, ObjectSymbol, SymbolFlags};
use std::collections::HashSet;
pub type Symbol = (String, u64, u64, &'static str);
pub fn parse(
    file: &object::File<'_>,
    include_static: bool,
) -> Result<Vec<Symbol>, Box<dyn std::error::Error + Send + Sync>> {
    let dynamic = file.section_by_name(".symtab").is_none();
    if dynamic && file.section_by_name(".dynsym").is_none() {
        return Err("no ELF symbol table".into());
    }
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for symbol in if dynamic {
        file.dynamic_symbols()
    } else {
        file.symbols()
    } {
        let SymbolFlags::Elf { st_info, .. } = symbol.flags() else {
            continue;
        };
        if !matches!(st_info & 0x0f, elf::STT_OBJECT | elf::STT_NOTYPE) {
            continue;
        }
        let binding = match st_info >> 4 {
            elf::STB_GLOBAL => "STB_GLOBAL",
            elf::STB_WEAK => "STB_WEAK",
            elf::STB_LOCAL
                if include_static
                    && st_info & 0x0f == elf::STT_OBJECT
                    && symbol.size() > 0
                    && symbol.address() != 0
                    && symbol.section_index().is_some() =>
            {
                "STB_LOCAL"
            }
            _ => continue,
        };
        let addr = symbol.address();
        let size = symbol.size();
        let name = symbol.name()?;
        if !name.is_empty() && (addr != 0 || size != 0) && seen.insert((name, addr)) {
            result.push((name.to_owned(), addr, size, binding));
        }
    }
    Ok(result)
}
