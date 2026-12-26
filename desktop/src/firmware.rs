//! Read-only, sampled comparison. A match says nothing about unsampled bytes.
use object::read::elf::{ElfFile32, FileHeader, ProgramHeader};
use object::{elf, LittleEndian};
use serde_json::{json, Value};
use std::{fs::File, io::Read, path::Path};

const FLASH_START: u32 = 0x0800_0000;
const FLASH_END: u32 = 0x0820_0000;
const MAX_FILE: u64 = 128 * 1024 * 1024;
const BLOCK: usize = 32;
const MAX_READS: usize = 4;

pub(crate) fn verify(
    path: &Path,
    read: impl FnMut(u32, usize) -> Result<Vec<u8>, String>,
) -> Value {
    let mut bytes = Vec::new();
    let Ok(file) = File::open(path) else {
        return unknown("无法打开 ELF 文件");
    };
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE)
        || file.take(MAX_FILE + 1).read_to_end(&mut bytes).is_err()
        || bytes.len() as u64 > MAX_FILE
    {
        return unknown("ELF 文件不可读或超过 128 MiB");
    }
    compare(&bytes, read)
}

fn unknown(message: &str) -> Value {
    json!({"status": "unknown", "message": message})
}

fn compare(bytes: &[u8], mut read: impl FnMut(u32, usize) -> Result<Vec<u8>, String>) -> Value {
    let Some(blocks) = flash_blocks(bytes) else {
        return unknown("ELF 损坏或不是小端 ARM ELF32 可执行文件");
    };
    if blocks.len() < 2 {
        return unknown("只读 Flash 段中缺少足够的有效样本");
    }

    // Spread reads across useful bytes, including both ends, even with sparse segments.
    let count = blocks.len().min(MAX_READS);
    let mut difference = None;
    for i in 0..count {
        let (address, expected) = blocks[i * (blocks.len() - 1) / (count - 1)];
        let Ok(actual) = read(address, BLOCK) else {
            return unknown(&format!("无法读取 Flash 0x{address:08X}"));
        };
        if actual.len() != BLOCK {
            return unknown(&format!("Flash 0x{address:08X} 返回长度异常"));
        }
        if let Some(offset) = expected.iter().zip(actual).position(|(&a, b)| a != b) {
            difference.get_or_insert(address + offset as u32);
        }
    }
    if let Some(address) = difference {
        json!({"status": "mismatch", "message": format!("Flash 抽样与 ELF 不一致（0x{address:08X}）"),
               "address": address, "samples": count})
    } else {
        json!({"status": "match", "message": format!("Flash 抽样与 ELF 一致（{count} 处，每处 {BLOCK} 字节，未校验整片）"),
               "samples": count})
    }
}

fn flash_blocks(bytes: &[u8]) -> Option<Vec<(u32, &[u8])>> {
    let file = ElfFile32::<LittleEndian>::parse(bytes).ok()?;
    let e = file.endian();
    let header = file.elf_header();
    if header.e_machine(e) != elf::EM_ARM
        || header.e_type(e) != elf::ET_EXEC
        || header.e_version(e) != u32::from(elf::EV_CURRENT)
        || usize::from(header.e_ehsize(e)) != std::mem::size_of_val(header)
        || header.e_phoff(e) < u32::from(header.e_ehsize(e))
    {
        return None;
    }

    let mut segments = Vec::new();
    for ph in file.elf_program_headers() {
        if ph.p_type(e) != elf::PT_LOAD || ph.p_filesz(e) == 0 {
            continue;
        }
        let data = ph.data(e, bytes).ok()?;
        if ph.p_filesz(e) > ph.p_memsz(e) {
            return None;
        }
        // Exclude RAM initializers and aliases. Never infer a target address from an offset.
        let start = ph.p_paddr(e);
        let end = start.checked_add(ph.p_filesz(e))?;
        if ph.p_flags(e) & (elf::PF_R | elf::PF_W) == elf::PF_R
            && ph.p_vaddr(e) == start
            && start >= FLASH_START
            && end <= FLASH_END
        {
            segments.push((start, end, data));
        }
    }
    segments.sort_unstable_by_key(|s| s.0);
    let mut previous_end = FLASH_START;
    let mut blocks = Vec::new();
    for (start, end, data) in segments {
        if start < previous_end {
            return None;
        }
        previous_end = end;
        for (i, block) in data.as_chunks::<BLOCK>().0.iter().enumerate() {
            // Ignore erased areas, sparse padding and repeated fill patterns.
            let meaningful = block.iter().filter(|&&b| b != 0 && b != 0xff).count();
            if meaningful >= BLOCK / 2 && block[..16] != block[16..] {
                blocks.push((start + (i * BLOCK) as u32, block.as_slice()));
            }
        }
    }
    Some(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(bytes: &mut [u8], pos: usize, n: u32) {
        bytes[pos..pos + 4].copy_from_slice(&n.to_le_bytes());
    }

    // Minimal ELF32 executable without a section table.
    fn image(segments: &[(u32, usize)]) -> Vec<u8> {
        let mut b = vec![0; 52 + 32 * segments.len()];
        b[..7].copy_from_slice(b"\x7fELF\x01\x01\x01");
        b[16..18].copy_from_slice(&elf::ET_EXEC.to_le_bytes());
        b[18..20].copy_from_slice(&elf::EM_ARM.to_le_bytes());
        put(&mut b, 20, 1);
        put(&mut b, 28, 52);
        b[40] = 52;
        b[42] = 32;
        b[44] = segments.len() as u8;
        for (i, &(address, size)) in segments.iter().enumerate() {
            let pos = 52 + 32 * i;
            let offset = b.len() as u32;
            put(&mut b, pos, elf::PT_LOAD);
            put(&mut b, pos + 4, offset);
            put(&mut b, pos + 8, address);
            put(&mut b, pos + 12, address);
            put(&mut b, pos + 16, size as u32);
            put(&mut b, pos + 20, size as u32);
            put(&mut b, pos + 24, elf::PF_R | elf::PF_X);
            b.extend((0..size).map(|n| n as u8));
        }
        b
    }

    fn no_reads(b: &[u8]) {
        assert_eq!(
            compare(b, |_, _| panic!("unexpected read"))["status"],
            "unknown"
        );
    }

    #[test]
    fn dispersed_and_bounded_across_segments() {
        let b = image(&[(FLASH_START, 1024), (FLASH_END - 64, 64)]);
        let mut reads = Vec::new();
        let result = compare(&b, |addr, len| {
            assert_eq!(len, 32);
            reads.push(addr);
            let base = if addr >= FLASH_END - 64 {
                FLASH_END - 64
            } else {
                FLASH_START
            };
            Ok((0..len).map(|i| (addr - base + i as u32) as u8).collect())
        });
        assert_eq!(result["status"], "match");
        assert_eq!(
            reads,
            [
                FLASH_START,
                FLASH_START + 352,
                FLASH_START + 704,
                FLASH_END - 32
            ]
        );
    }

    #[test]
    fn reports_first_difference_but_requires_complete_reads() {
        let b = image(&[(FLASH_START, 64)]);
        let mismatch = compare(&b, |_, len| Ok(vec![0; len]));
        assert_eq!(mismatch["status"], "mismatch");
        assert_eq!(mismatch["address"], FLASH_START + 1);
        for bad in [Err("offline".to_owned()), Ok(vec![0; 31]), Ok(vec![0; 33])] {
            let result = compare(&b, |addr, len| {
                if addr == FLASH_START {
                    Ok(vec![0; len])
                } else {
                    bad.clone()
                }
            });
            assert_eq!(result["status"], "unknown");
        }
    }

    #[test]
    fn excludes_unsafe_ranges_and_non_firmware_segments() {
        for addr in [
            0x2000_0000,
            0x4000_0000,
            FLASH_START - 1,
            FLASH_END - 63,
            u32::MAX,
        ] {
            no_reads(&image(&[(addr, 64)]));
        }
        for (field, value) in [
            (0, elf::PT_NOTE),
            (8, 0x2000_0000),
            (12, 0x4000_0000),
            (16, 0),
            (24, elf::PF_R | elf::PF_W),
            (24, elf::PF_X),
        ] {
            let mut b = image(&[(FLASH_START, 64)]);
            put(&mut b, 52 + field, value);
            no_reads(&b);
        }
    }

    #[test]
    fn skips_padding_and_insufficient_samples() {
        no_reads(&image(&[(FLASH_START, 63)]));
        for fill in [0, 0xff, 0xaa] {
            let mut b = image(&[(FLASH_START, 128)]);
            b[84..180].fill(fill);
            no_reads(&b);
        }
    }

    #[test]
    fn rejects_invalid_input_before_reading() {
        assert_eq!(verify(Path::new(""), |_, _| panic!())["status"], "unknown");
        no_reads(b"not ELF");
        no_reads(&image(&[(FLASH_START, 64), (FLASH_START + 32, 64)]));
        let mut b = image(&[(FLASH_START, 64), (FLASH_START + 128, 64)]);
        for (pos, value) in [(4, 2), (5, 2), (16, 1), (18, 3), (20, 0), (40, 0), (72, 1)] {
            let mut invalid = b.clone();
            invalid[pos] = value;
            no_reads(&invalid);
        }
        b.pop();
        no_reads(&b);
    }
}
