"""ELF symbol resolution and DWARF type layout using pyelftools."""

from __future__ import annotations

from dataclasses import dataclass, field
from pathlib import Path


@dataclass
class Symbol:
    name: str
    addr: int
    size: int
    binding: str = ""


@dataclass
class TypeNode:
    """A parsed C type node (base / array / struct / union / pointer)."""

    kind: str  # "base" | "array" | "struct" | "union" | "ptr"
    name: str
    size: int = 0
    dtype: str = ""  # base dtype token for kind == "base"
    count: int = 1  # array element count
    elem: "TypeNode | None" = None  # array element type
    members: list = field(default_factory=list)  # [(name, byte_offset, TypeNode)] for struct/union


_SYM_TYPE_NAMES = {
    "STT_OBJECT": "object",
    "STT_FUNC": "function",
    "STT_NOTYPE": "notype",
    "STT_SECTION": "section",
    "STT_FILE": "file",
}

_BASE_MAP = {
    "char": ("i8", 1),
    "signed char": ("i8", 1),
    "unsigned char": ("u8", 1),
    "short": ("i16", 2),
    "short int": ("i16", 2),
    "signed short": ("i16", 2),
    "short unsigned int": ("u16", 2),
    "unsigned short": ("u16", 2),
    "int": ("i32", 4),
    "signed int": ("i32", 4),
    "unsigned int": ("u32", 4),
    "long": ("i32", 4),
    "long int": ("i32", 4),
    "signed long": ("i32", 4),
    "unsigned long": ("u32", 4),
    "long unsigned int": ("u32", 4),
    "long long": ("i64", 8),
    "long long int": ("i64", 8),
    "signed long long": ("i64", 8),
    "long long unsigned int": ("u64", 8),
    "unsigned long long": ("u64", 8),
    "float": ("f32", 4),
    "double": ("f64", 8),
    "long double": ("f64", 8),
    "_Bool": ("u8", 1),
    "bool": ("u8", 1),
    "wchar_t": ("u32", 4),
    "enum": ("i32", 4),
}


def _sym_type(type_str: str) -> str:
    return _SYM_TYPE_NAMES.get(type_str, type_str)


def list_symbols(elf_path: str | Path) -> list[Symbol]:
    """Return all global/weak object symbols with an address and size."""
    from elftools.elf.elffile import ELFFile

    elf_path = Path(elf_path)
    result: list[Symbol] = []
    seen: set[str] = set()

    with open(elf_path, "rb") as fh:
        elf = ELFFile(fh)
        symtab = elf.get_section_by_name(".symtab")
        if symtab is None:
            symtab = elf.get_section_by_name(".dynsym")

        if symtab is None:
            raise ValueError(f"{elf_path}: no .symtab or .dynsym section found")

        for sym in symtab.iter_symbols():
            if sym.name is None or sym.name == "":
                continue
            info = sym["st_info"]
            binding = info["bind"]
            type_str = _sym_type(info["type"])
            # STT_OBJECT only for variables; STT_NOTYPE sometimes holds statics.
            if type_str not in ("object", "notype"):
                continue
            if binding not in ("STB_GLOBAL", "STB_WEAK"):
                continue
            addr = sym["st_value"]
            size = sym["st_size"]
            if addr == 0 and size == 0:
                continue
            # Dedupe (dynsym + symtab may both appear).
            key = (sym.name, addr)
            if key in seen:
                continue
            seen.add(key)
            result.append(Symbol(sym.name, addr, size, binding))

    result.sort(key=lambda s: (s.name.lower(), s.addr))
    return result


def resolve_symbol(elf_path: str | Path, name: str) -> Symbol | None:
    for sym in list_symbols(elf_path):
        if sym.name == name:
            return sym
    return None


def infer_dtype(name: str, size: int) -> tuple[str, int]:
    """Heuristic dtype inference: returns (base_type, count).

    base_type is one of u8/i8/u16/i16/u32/i32/u64/i64/f32/f64.
    """
    n = name.lower()
    if size <= 0:
        return ("u8", 0)
    if "quat" in n or "quaternion" in n:
        if size % 4 == 0:
            return ("f32", size // 4)
    if n in ("q", "joint", "joints", "q_joint", "arm_q", "qpos") or "joint_q" in n:
        if size % 4 == 0:
            return ("f32", size // 4)
    if "dq" in n or "qvel" in n:
        if size % 4 == 0:
            return ("f32", size // 4)
    if size == 1:
        return ("u8", 1)
    if size == 2:
        return ("u16", 1)
    if size == 4:
        return ("f32", 1)
    if size == 8:
        return ("f64", 1)
    # fallback: guess from divisibility (most MCU arrays are 4-byte-aligned floats)
    if size % 4 == 0:
        return ("f32", size // 4)
    if size % 2 == 0:
        return ("u16", size // 2)
    return ("u8", size)


def format_bytes(data: bytes) -> str:
    return " ".join(f"{b:02X}" for b in data)


# --------------------------------------------------------------------------
# DWARF type layout (for expanding structs / arrays in the GUI)
# --------------------------------------------------------------------------

def _read_uleb(data: bytes, i: int = 0) -> tuple[int, int]:
    r = 0
    s = 0
    while i < len(data):
        b = data[i]
        i += 1
        r |= (b & 0x7F) << s
        if not (b & 0x80):
            break
        s += 7
    return r, i


def _attr_name(die, attr="DW_AT_name") -> str:
    a = die.attributes.get(attr)
    if a is None:
        return ""
    v = a.value
    if isinstance(v, bytes):
        return v.decode("utf-8", "replace")
    return str(v)


def _get_ref(die, dwarf, cu, attr="DW_AT_type"):
    a = die.attributes.get(attr)
    if a is None:
        return None
    v = a.value
    try:
        return dwarf.get_DIE_from_refaddr(v + cu.cu_offset)
    except Exception:  # noqa: BLE001
        try:
            return dwarf.get_DIE_from_refaddr(v)
        except Exception:  # noqa: BLE001
            return None


def _member_offset(die) -> int:
    loc = die.attributes.get("DW_AT_data_member_location")
    if loc is not None:
        v = loc.value
        if isinstance(v, int):
            return v
        if isinstance(v, bytes) and len(v) >= 2 and v[0] == 0x23:  # DW_OP_plus_uconst
            try:
                return _read_uleb(v, 1)[0]
            except Exception:  # noqa: BLE001
                pass
        return 0
    bit = die.attributes.get("DW_AT_data_bit_offset")
    if bit is not None:
        try:
            return int(bit.value) // 8
        except Exception:  # noqa: BLE001
            return 0
    return 0


def _parse_type(die, dwarf, cu, depth: int = 0) -> TypeNode | None:
    if depth > 24:
        return None
    tag = die.tag
    name = _attr_name(die)

    if tag in ("DW_TAG_const_type", "DW_TAG_volatile_type", "DW_TAG_typedef",
               "DW_TAG_restrict_type", "DW_TAG_atomic_type"):
        ref = _get_ref(die, dwarf, cu)
        if ref is not None and ref.offset != die.offset:
            node = _parse_type(ref, dwarf, cu, depth + 1)
            if node is not None:
                return node
        return None

    size_attr = die.attributes.get("DW_AT_byte_size")
    size = int(size_attr.value) if size_attr is not None else 0

    if tag == "DW_TAG_pointer_type":
        return TypeNode("ptr", name or "ptr", size or 4)

    if tag == "DW_TAG_base_type":
        nm = name.strip()
        dtype, sz = _BASE_MAP.get(nm, ("u8", size or 1))
        if nm.startswith("enum"):
            dtype, sz = ("i32", size or 4)
        return TypeNode("base", nm, size or sz, dtype=dtype)

    if tag == "DW_TAG_array_type":
        elem_ref = _get_ref(die, dwarf, cu)
        elem = _parse_type(elem_ref, dwarf, cu, depth + 1) if elem_ref is not None else None
        count = 1
        for child in die.iter_children():
            if child.tag != "DW_TAG_subrange_type":
                continue
            ub = child.attributes.get("DW_AT_upper_bound")
            cnt = child.attributes.get("DW_AT_count")
            if ub is not None:
                try:
                    count = max(count, int(ub.value) + 1)
                except Exception:  # noqa: BLE001
                    pass
            elif cnt is not None:
                try:
                    count = max(count, int(cnt.value))
                except Exception:  # noqa: BLE001
                    pass
        esize = elem.size if elem is not None else 4
        total = size or esize * count
        if elem is not None and elem.size > 0 and total and total // elem.size > count:
            count = total // elem.size
        ename = (elem.name if elem is not None else "?") + f"[{count}]"
        return TypeNode("array", ename, total, elem=elem, count=count)

    if tag in ("DW_TAG_structure_type", "DW_TAG_class_type", "DW_TAG_union_type"):
        if die.attributes.get("DW_AT_declaration"):
            return None
        members: list = []
        for child in die.iter_children():
            if child.tag != "DW_TAG_member":
                continue
            mname = _attr_name(child)
            if not mname:
                continue
            mtype_ref = _get_ref(child, dwarf, cu)
            mtype = _parse_type(mtype_ref, dwarf, cu, depth + 1) if mtype_ref is not None else None
            if mtype is None:
                continue
            off = _member_offset(child)
            members.append((mname, off, mtype))
        kind = "union" if tag == "DW_TAG_union_type" else "struct"
        return TypeNode(kind, name or f"{kind}", size, members=members)

    return None


def load_dwarf_types(elf_path: str | Path) -> dict[str, TypeNode]:
    """Parse DWARF debug info: returns {variable_name: TypeNode} for global vars.

    Empty dict when the ELF has no debug info or parsing fails.
    """
    from elftools.elf.elffile import ELFFile

    elf_path = Path(elf_path)
    result: dict[str, TypeNode] = {}
    try:
        with open(elf_path, "rb") as fh:
            elf = ELFFile(fh)
            if not elf.has_dwarf_info():
                return result
            dwarf = elf.get_dwarf_info()
            for cu in dwarf.iter_CUs():
                for die in cu.iter_DIEs():
                    if die.tag != "DW_TAG_variable":
                        continue
                    vname = _attr_name(die)
                    if not vname:
                        continue
                    ref = _get_ref(die, dwarf, cu)
                    if ref is None:
                        continue
                    node = _parse_type(ref, dwarf, cu)
                    if node is not None and node.size > 0:
                        result[vname] = node
    except Exception:  # noqa: BLE001
        return {}
    return result
