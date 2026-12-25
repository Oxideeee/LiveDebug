//! Bounded, static DWARF expansion. Never follow target pointers.
use crate::dwarf::{self, Index, Layout};
use serde_json::{json, Value};

fn attr_i128(node: &Layout, key: &str) -> Option<i128> {
    Some(node.2.iter().find(|v| v.0 == key)?.1)
}
fn attr(node: &Layout, key: &str) -> Option<u64> {
    attr_i128(node, key)?.try_into().ok()
}
fn target(node: &Layout) -> Option<usize> {
    attr(node, "DW_AT_type")?.try_into().ok()
}

fn int_dtype(size: u64, signed: bool) -> Option<String> {
    matches!(size, 1 | 2 | 4).then(|| format!("{}{}", if signed { "i" } else { "u" }, size * 8))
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
        if node.0 == "DW_TAG_enumeration_type" {
            return attr(node, "DW_AT_byte_size")
                .or_else(|| target(node).and_then(|t| self.size(t, depth.saturating_sub(1))));
        }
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
    fn base_dtype(&self, node: &Layout, size: u64) -> String {
        match attr(node, "DW_AT_encoding") {
            Some(4) if matches!(size, 4 | 8) => format!("f{}", size * 8),
            Some(5 | 6) if matches!(size, 1 | 2 | 4) => format!("i{}", size * 8),
            Some(2 | 7 | 8) if matches!(size, 1 | 2 | 4) => format!("u{}", size * 8),
            _ => node.1.clone(),
        }
    }
    fn enum_info(&self, node: &Layout, size: u64) -> (String, Option<Value>) {
        let mut signed = false;
        let mut has_sign_hint = false;
        let check_enc = |enc: Option<u64>, signed: &mut bool, hint: &mut bool| match enc {
            Some(5 | 6) => {
                *signed = true;
                *hint = true;
            }
            Some(2 | 7 | 8) => {
                *signed = false;
                *hint = true;
            }
            _ => {}
        };
        check_enc(attr(node, "DW_AT_encoding"), &mut signed, &mut has_sign_hint);
        if let Some(base) = target(node).and_then(|t| self.resolve(t)) {
            if base.0 == "DW_TAG_base_type" {
                check_enc(attr(base, "DW_AT_encoding"), &mut signed, &mut has_sign_hint);
            }
        }
        let mut raw_items = Vec::new();
        for key in &node.3 {
            let Some(child) = self.0 .0.get(key) else {
                continue;
            };
            if child.0 != "DW_TAG_enumerator" || child.1.is_empty() {
                continue;
            }
            let Some(val) = attr_i128(child, "DW_AT_const_value") else {
                continue;
            };
            if val < 0 {
                signed = true;
                has_sign_hint = true;
            }
            raw_items.push((val, child.1.as_str()));
        }
        if !has_sign_hint {
            signed = false;
        }
        let bits = (size * 8).min(64) as u32;
        let mut map = serde_json::Map::new();
        for (mut val, ename) in raw_items {
            if signed && bits > 0 && bits < 128 && val >= (1i128 << (bits - 1)) {
                val -= 1i128 << bits;
            }
            map.entry(val.to_string())
                .or_insert_with(|| json!(ename));
        }
        let dtype = int_dtype(size, signed).unwrap_or_else(|| "enum".into());
        let enum_map = (!map.is_empty()).then_some(Value::Object(map));
        (dtype, enum_map)
    }
    fn bitfield_row(
        &self,
        member: &Layout,
        parent_name: &str,
        parent_addr: u64,
        parent_size: u64,
        is_union: bool,
        bit_size: u64,
    ) -> Option<Value> {
        if bit_size == 0 || bit_size > 32 {
            return None;
        }
        let child_id = target(member)?;
        let mnode = self.resolve(child_id)?;
        let m_size = self.size(child_id, 8).filter(|&n| n > 0)?;
        let (m_dtype, enum_map) = match mnode.0 {
            "DW_TAG_base_type" => (self.base_dtype(mnode, m_size), None),
            "DW_TAG_enumeration_type" => self.enum_info(mnode, m_size),
            _ => return None,
        };
        let signed = match m_dtype.as_str() {
            "i8" | "i16" | "i32" => true,
            "u8" | "u16" | "u32" => false,
            _ => return None,
        };
        let attr_bs = attr(member, "DW_AT_byte_size").filter(|s| matches!(s, 1 | 2 | 4));
        let preferred_csize = attr_bs
            .or_else(|| matches!(m_size, 1 | 2 | 4).then_some(m_size))
            .unwrap_or(4);
        let (byte_off, lsb_bit, csize) = if let Some(abs_bit) = attr(member, "DW_AT_data_bit_offset")
        {
            let c_bits = preferred_csize * 8;
            let aligned_byte = (abs_bit / c_bits) * preferred_csize;
            let aligned_lsb = abs_bit % c_bits;
            if aligned_lsb + bit_size <= c_bits
                && aligned_byte
                    .checked_add(preferred_csize)
                    .is_some_and(|end| end <= parent_size)
            {
                (aligned_byte, aligned_lsb, preferred_csize)
            } else {
                let raw_byte = abs_bit / 8;
                let raw_lsb = abs_bit % 8;
                let fit_csize = [1u64, 2, 4].into_iter().find(|&c| {
                    raw_lsb + bit_size <= c * 8
                        && raw_byte.checked_add(c).is_some_and(|end| end <= parent_size)
                })?;
                (raw_byte, raw_lsb, fit_csize)
            }
        } else {
            let byte_off =
                attr(member, "DW_AT_data_member_location").or(is_union.then_some(0))?;
            let c_bits = preferred_csize * 8;
            let lsb_bit = if let Some(msb_off) = attr(member, "DW_AT_bit_offset") {
                c_bits.checked_sub(msb_off + bit_size)?
            } else {
                0
            };
            if lsb_bit + bit_size > c_bits
                || byte_off
                    .checked_add(preferred_csize)
                    .is_none_or(|end| end > parent_size)
            {
                return None;
            }
            (byte_off, lsb_bit, preferred_csize)
        };
        let field_addr = parent_addr.checked_add(byte_off)?;
        field_addr.checked_add(csize)?;
        let cdtype = int_dtype(csize, signed)?;
        let mut row = json!({
            "name": format!("{parent_name}.{}", member.1),
            "addr": format!("0x{field_addr:08X}"),
            "size": csize,
            "dtype": cdtype,
            "bit_offset": lsb_bit,
            "bit_size": bit_size,
            "member": true
        });
        if let Some(map) = enum_map {
            row["enum_map"] = map;
        }
        Some(row)
    }
    #[allow(clippy::too_many_arguments)]
    fn expand_dynamic_inline(
        &self,
        id: usize,
        name: &str,
        ptr_root: u64,
        offsets: &[u64],
        depth: u8,
        seen: &mut std::collections::HashSet<usize>,
        rows: &mut Vec<Value>,
    ) {
        if depth > 6 || rows.len() >= 1024 || offsets.is_empty() {
            return;
        }
        let Some(node) = self.resolve(id) else {
            return;
        };
        let Some(size) = self.size(id, 8).filter(|&n| n > 0) else {
            return;
        };
        let root_hex = format!("0x{ptr_root:08X}");
        match node.0 {
            "DW_TAG_base_type" | "DW_TAG_enumeration_type" => {
                let (dtype, enum_map) = if node.0 == "DW_TAG_base_type" {
                    (self.base_dtype(node, size), None)
                } else {
                    self.enum_info(node, size)
                };
                let mut row = json!({
                    "name": name,
                    "addr": "0x00000000",
                    "size": size,
                    "dtype": dtype,
                    "member": true,
                    "is_dynamic_ptr": true,
                    "ptr_root": root_hex,
                    "deref_offsets": offsets,
                });
                if let Some(map) = enum_map {
                    row["enum_map"] = map;
                }
                rows.push(row);
            }
            "DW_TAG_pointer_type" if matches!(size, 4 | 8) => {
                rows.push(json!({
                    "name": name,
                    "addr": "0x00000000",
                    "size": size,
                    "dtype": "ptr",
                    "is_ptr": true,
                    "member": true,
                    "is_dynamic_ptr": true,
                    "ptr_root": root_hex,
                    "deref_offsets": offsets,
                }));
                if let Some(inner) = target(node) {
                    self.expand_dynamic(
                        inner,
                        name,
                        ptr_root,
                        offsets,
                        depth + 1,
                        seen,
                        rows,
                    );
                }
            }
            "DW_TAG_array_type" => {
                let Some(elem) = target(node) else { return };
                let Some(stride) = self.size(elem, 8).filter(|&n| n > 0) else {
                    return;
                };
                let count = size / stride;
                let mut row = json!({
                    "name": name,
                    "addr": "0x00000000",
                    "size": size,
                    "dtype": "array",
                    "count": count,
                    "member": true,
                    "is_dynamic_ptr": true,
                    "ptr_root": root_hex,
                    "deref_offsets": offsets,
                });
                if let Some(base) = self.resolve(elem) {
                    if matches!(base.0, "DW_TAG_base_type" | "DW_TAG_enumeration_type") {
                        let (edtype, emap) = if base.0 == "DW_TAG_base_type" {
                            (self.base_dtype(base, stride), None)
                        } else {
                            self.enum_info(base, stride)
                        };
                        row["dtype"] = json!(edtype);
                        if let Some(map) = emap {
                            row["enum_map"] = map;
                        }
                    }
                }
                rows.push(row);
                for i in 0..count.min(64) {
                    if rows.len() >= 1024 {
                        break;
                    }
                    let mut next_offs = offsets.to_vec();
                    if let Some(last) = next_offs.last_mut() {
                        *last = last.saturating_add(i * stride);
                    }
                    self.expand_dynamic_inline(
                        elem,
                        &format!("{name}[{i}]"),
                        ptr_root,
                        &next_offs,
                        depth + 1,
                        seen,
                        rows,
                    );
                }
            }
            "DW_TAG_structure_type" | "DW_TAG_class_type" | "DW_TAG_union_type" => {
                if !seen.insert(id) {
                    return;
                }
                let is_union = node.0 == "DW_TAG_union_type";
                rows.push(json!({
                    "name": name,
                    "addr": "0x00000000",
                    "size": size,
                    "dtype": if is_union { "union" } else { "struct" },
                    "is_struct": true,
                    "member": true,
                    "is_dynamic_ptr": true,
                    "ptr_root": root_hex,
                    "deref_offsets": offsets,
                }));
                for key in &node.3 {
                    if rows.len() >= 1024 {
                        break;
                    }
                    let Some(member) = self.0 .0.get(key) else {
                        continue;
                    };
                    if let Some(bit_size) = attr(member, "DW_AT_bit_size").filter(|&b| b > 0) {
                        if member.1.is_empty() {
                            continue;
                        }
                        if let Some(mut row) =
                            self.bitfield_row(member, name, 0, size, is_union, bit_size)
                        {
                            let byte_off = u64::from_str_radix(
                                row["addr"].as_str().unwrap_or("0").trim_start_matches("0x"),
                                16,
                            )
                            .unwrap_or(0);
                            let mut next_offs = offsets.to_vec();
                            if let Some(last) = next_offs.last_mut() {
                                *last = last.saturating_add(byte_off);
                            }
                            row["addr"] = json!("0x00000000");
                            row["is_dynamic_ptr"] = json!(true);
                            row["ptr_root"] = json!(root_hex);
                            row["deref_offsets"] = json!(next_offs);
                            rows.push(row);
                        }
                        continue;
                    }
                    let Some(offset) =
                        attr(member, "DW_AT_data_member_location").or(is_union.then_some(0))
                    else {
                        continue;
                    };
                    let Some(child_id) = target(member) else {
                        continue;
                    };
                    if self
                        .size(child_id, 8)
                        .and_then(|n| n.checked_add(offset))
                        .is_none_or(|end| end > size)
                    {
                        continue;
                    }
                    let mut next_offs = offsets.to_vec();
                    if let Some(last) = next_offs.last_mut() {
                        *last = last.saturating_add(offset);
                    }
                    if member.1.is_empty() {
                        if let Some(cnode) = self.resolve(child_id) {
                            if matches!(
                                cnode.0,
                                "DW_TAG_structure_type" | "DW_TAG_class_type" | "DW_TAG_union_type"
                            ) {
                                self.expand_dynamic_struct_members(
                                    cnode,
                                    name,
                                    ".",
                                    ptr_root,
                                    &next_offs,
                                    true,
                                    depth + 1,
                                    seen,
                                    rows,
                                );
                            }
                        }
                        continue;
                    }
                    self.expand_dynamic_inline(
                        child_id,
                        &format!("{name}.{}", member.1),
                        ptr_root,
                        &next_offs,
                        depth + 1,
                        seen,
                        rows,
                    );
                }
                seen.remove(&id);
            }
            _ => {}
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn expand_dynamic_struct_members(
        &self,
        node: &Layout,
        parent_name: &str,
        sep: &str,
        ptr_root: u64,
        prefix_offsets: &[u64],
        add_to_last: bool,
        depth: u8,
        seen: &mut std::collections::HashSet<usize>,
        rows: &mut Vec<Value>,
    ) {
        let is_union = node.0 == "DW_TAG_union_type";
        let Some(size) = attr(node, "DW_AT_byte_size").filter(|&n| n > 0) else {
            return;
        };
        let root_hex = format!("0x{ptr_root:08X}");
        let make_offs = |off: u64| -> Vec<u64> {
            let mut v = prefix_offsets.to_vec();
            if add_to_last {
                if let Some(last) = v.last_mut() {
                    *last = last.saturating_add(off);
                }
            } else {
                v.push(off);
            }
            v
        };
        for key in &node.3 {
            if rows.len() >= 1024 {
                break;
            }
            let Some(member) = self.0 .0.get(key) else {
                continue;
            };
            if let Some(bit_size) = attr(member, "DW_AT_bit_size").filter(|&b| b > 0) {
                if member.1.is_empty() {
                    continue;
                }
                let mname = format!("{parent_name}{sep}{}", member.1);
                if let Some(mut row) =
                    self.bitfield_row(member, parent_name, 0, size, is_union, bit_size)
                {
                    let byte_off = u64::from_str_radix(
                        row["addr"].as_str().unwrap_or("0").trim_start_matches("0x"),
                        16,
                    )
                    .unwrap_or(0);
                    row["name"] = json!(mname);
                    row["addr"] = json!("0x00000000");
                    row["is_dynamic_ptr"] = json!(true);
                    row["ptr_root"] = json!(root_hex);
                    row["deref_offsets"] = json!(make_offs(byte_off));
                    rows.push(row);
                }
                continue;
            }
            let Some(offset) =
                attr(member, "DW_AT_data_member_location").or(is_union.then_some(0))
            else {
                continue;
            };
            let Some(child_id) = target(member) else {
                continue;
            };
            if self
                .size(child_id, 8)
                .and_then(|n| n.checked_add(offset))
                .is_none_or(|end| end > size)
            {
                continue;
            }
            let offsets = make_offs(offset);
            if member.1.is_empty() {
                if let Some(cnode) = self.resolve(child_id) {
                    if matches!(
                        cnode.0,
                        "DW_TAG_structure_type" | "DW_TAG_class_type" | "DW_TAG_union_type"
                    ) {
                        self.expand_dynamic_struct_members(
                            cnode,
                            parent_name,
                            sep,
                            ptr_root,
                            &offsets,
                            true,
                            depth + 1,
                            seen,
                            rows,
                        );
                    }
                }
                continue;
            }
            let mname = format!("{parent_name}{sep}{}", member.1);
            self.expand_dynamic_inline(child_id, &mname, ptr_root, &offsets, depth, seen, rows);
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn expand_dynamic(
        &self,
        id: usize,
        parent_name: &str,
        ptr_root: u64,
        prefix_offsets: &[u64],
        depth: u8,
        seen: &mut std::collections::HashSet<usize>,
        rows: &mut Vec<Value>,
    ) {
        if depth > 5 || rows.len() >= 1024 || !seen.insert(id) {
            return;
        }
        let Some(node) = self.resolve(id) else {
            seen.remove(&id);
            return;
        };
        let Some(size) = self.size(id, 8).filter(|&n| n > 0) else {
            seen.remove(&id);
            return;
        };
        let root_hex = format!("0x{ptr_root:08X}");
        match node.0 {
            "DW_TAG_base_type" | "DW_TAG_enumeration_type" => {
                let (dtype, enum_map) = if node.0 == "DW_TAG_base_type" {
                    (self.base_dtype(node, size), None)
                } else {
                    self.enum_info(node, size)
                };
                if matches!(
                    dtype.as_str(),
                    "u8" | "i8" | "u16" | "i16" | "u32" | "i32" | "f32" | "f64"
                ) {
                    let mut offsets = prefix_offsets.to_vec();
                    offsets.push(0);
                    let mut row = json!({
                        "name": format!("*{parent_name}"),
                        "addr": "0x00000000",
                        "size": size,
                        "dtype": dtype,
                        "member": true,
                        "is_dynamic_ptr": true,
                        "ptr_root": root_hex,
                        "deref_offsets": offsets,
                    });
                    if let Some(map) = enum_map {
                        row["enum_map"] = map;
                    }
                    rows.push(row);
                }
            }
            "DW_TAG_pointer_type" if matches!(size, 4 | 8) => {
                let mut offsets = prefix_offsets.to_vec();
                offsets.push(0);
                let deref_name = format!("*{parent_name}");
                rows.push(json!({
                    "name": deref_name,
                    "addr": "0x00000000",
                    "size": size,
                    "dtype": "ptr",
                    "is_ptr": true,
                    "member": true,
                    "is_dynamic_ptr": true,
                    "ptr_root": root_hex,
                    "deref_offsets": offsets,
                }));
                if let Some(inner) = target(node) {
                    self.expand_dynamic(
                        inner,
                        &deref_name,
                        ptr_root,
                        &offsets,
                        depth + 1,
                        seen,
                        rows,
                    );
                }
            }
            "DW_TAG_array_type" => {
                let Some(elem) = target(node) else {
                    seen.remove(&id);
                    return;
                };
                let Some(stride) = self.size(elem, 8).filter(|&n| n > 0) else {
                    seen.remove(&id);
                    return;
                };
                let count = size / stride;
                let base = if parent_name.starts_with('*') {
                    format!("({parent_name})")
                } else {
                    parent_name.to_owned()
                };
                for i in 0..count.min(64) {
                    if rows.len() >= 1024 {
                        break;
                    }
                    let mut offsets = prefix_offsets.to_vec();
                    offsets.push(i * stride);
                    self.expand_dynamic_inline(
                        elem,
                        &format!("{base}[{i}]"),
                        ptr_root,
                        &offsets,
                        depth + 1,
                        seen,
                        rows,
                    );
                }
            }
            "DW_TAG_structure_type" | "DW_TAG_class_type" | "DW_TAG_union_type" => {
                let base = if parent_name.starts_with('*') {
                    format!("({parent_name})")
                } else {
                    parent_name.to_owned()
                };
                self.expand_dynamic_struct_members(
                    node,
                    &base,
                    "->",
                    ptr_root,
                    prefix_offsets,
                    false,
                    depth + 1,
                    seen,
                    rows,
                );
            }
            _ => {}
        }
        seen.remove(&id);
    }
    #[allow(clippy::too_many_arguments)]
    fn expand_array_dims(
        &self,
        elem: usize,
        dims: &[u64],
        name: &str,
        addr: u64,
        depth: u8,
        rows: &mut Vec<Value>,
    ) {
        if depth > 8 || rows.len() >= 1024 || dims.is_empty() {
            return;
        }
        let Some(elem_size) = self.size(elem, 8).filter(|&n| n > 0) else {
            return;
        };
        let sub_count: u64 = dims[1..].iter().copied().fold(1u64, u64::saturating_mul);
        let stride = elem_size.saturating_mul(sub_count);
        if stride == 0 {
            return;
        }
        for i in 0..dims[0].min(64) {
            if rows.len() >= 1024 {
                break;
            }
            let item_name = format!("{name}[{i}]");
            let item_addr = addr + i * stride;
            if dims.len() == 1 {
                self.expand(elem, &item_name, item_addr, depth + 1, rows);
            } else {
                let mut row = json!({
                    "name": item_name,
                    "addr": format!("0x{item_addr:08X}"),
                    "size": stride,
                    "dtype": "array",
                    "count": dims[1],
                    "member": true,
                });
                if dims.len() == 2 {
                    if let Some(base) = self.resolve(elem) {
                        if matches!(base.0, "DW_TAG_base_type" | "DW_TAG_enumeration_type") {
                            let (dt, emap) = if base.0 == "DW_TAG_base_type" {
                                (self.base_dtype(base, elem_size), None)
                            } else {
                                self.enum_info(base, elem_size)
                            };
                            row["dtype"] = json!(dt);
                            if let Some(map) = emap {
                                row["enum_map"] = map;
                            }
                        }
                    }
                }
                rows.push(row);
                self.expand_array_dims(elem, &dims[1..], &item_name, item_addr, depth + 1, rows);
            }
        }
    }
    fn expand_struct_members(
        &self,
        node: &Layout,
        name: &str,
        addr: u64,
        size: u64,
        depth: u8,
        rows: &mut Vec<Value>,
    ) {
        let is_union = node.0 == "DW_TAG_union_type";
        for key in &node.3 {
            if rows.len() >= 1024 {
                break;
            }
            let Some(member) = self.0 .0.get(key) else {
                continue;
            };
            if let Some(bit_size) = attr(member, "DW_AT_bit_size").filter(|&b| b > 0) {
                if member.1.is_empty() {
                    continue;
                }
                if let Some(row) = self.bitfield_row(member, name, addr, size, is_union, bit_size) {
                    rows.push(row);
                }
                continue;
            }
            let Some(offset) =
                attr(member, "DW_AT_data_member_location").or(is_union.then_some(0))
            else {
                continue;
            };
            let Some(child) = target(member) else {
                continue;
            };
            let Some(csize) = self
                .size(child, 8)
                .filter(|&n| n > 0 && n.checked_add(offset).is_some_and(|end| end <= size))
            else {
                continue;
            };
            if member.1.is_empty() {
                // Anonymous struct/union member: flatten directly into parent (C11/C++ standard)
                if let Some(cnode) = self.resolve(child) {
                    if matches!(
                        cnode.0,
                        "DW_TAG_structure_type" | "DW_TAG_class_type" | "DW_TAG_union_type"
                    ) {
                        self.expand_struct_members(cnode, name, addr + offset, csize, depth, rows);
                    }
                }
                continue;
            }
            self.expand(
                child,
                &format!("{name}.{}", member.1),
                addr + offset,
                depth + 1,
                rows,
            );
        }
    }
    fn expand(&self, id: usize, name: &str, addr: u64, depth: u8, rows: &mut Vec<Value>) {
        if depth > 8 || rows.len() >= 1024 {
            return;
        }
        let Some(node) = self.resolve(id) else { return };
        let Some(size) = self
            .size(id, 8)
            .filter(|&n| n > 0 && addr.checked_add(n).is_some())
        else {
            return;
        };
        let (dtype, enum_map) = match node.0 {
            "DW_TAG_base_type" => (self.base_dtype(node, size), None),
            "DW_TAG_array_type" => ("array".into(), None),
            "DW_TAG_pointer_type" => ("ptr".into(), None),
            "DW_TAG_enumeration_type" => self.enum_info(node, size),
            "DW_TAG_union_type" => ("union".into(), None),
            "DW_TAG_structure_type" | "DW_TAG_class_type" => ("struct".into(), None),
            _ => return,
        };
        let index = rows.len();
        let mut row = json!({"name":name,"addr":format!("0x{addr:08X}"),"size":size,"dtype":dtype,"member":depth>0});
        if dtype == "ptr" {
            row["is_ptr"] = json!(true);
        }
        if matches!(dtype.as_str(), "struct" | "union") {
            row["is_struct"] = json!(true);
        }
        if let Some(map) = enum_map {
            row["enum_map"] = map;
        }
        rows.push(row);
        if dtype == "ptr" {
            if matches!(size, 4 | 8) && depth < 3 {
                if let Some(pointee) = target(node) {
                    let mut seen = std::collections::HashSet::new();
                    self.expand_dynamic(pointee, name, addr, &[], depth + 1, &mut seen, rows);
                }
            }
            return;
        }
        if dtype == "array" {
            let Some(elem) = target(node) else { return };
            let Some(stride) = self.size(elem, 8).filter(|n| *n > 0) else {
                return;
            };
            let dims: Vec<u64> = node
                .3
                .iter()
                .filter_map(|key| {
                    let dim = self.0 .0.get(key)?;
                    attr(dim, "DW_AT_count")
                        .or_else(|| attr(dim, "DW_AT_upper_bound")?.checked_add(1))
                })
                .filter(|&c| c > 0)
                .collect();
            if dims.len() == 1 {
                rows[index]["count"] = json!(size / stride);
                if let Some(base) = self.resolve(elem) {
                    if matches!(base.0, "DW_TAG_base_type" | "DW_TAG_enumeration_type") {
                        let mut sample = Vec::new();
                        self.expand(elem, name, addr, 0, &mut sample);
                        if let Some(v) = sample.first() {
                            rows[index]["dtype"] = v["dtype"].clone();
                            if v.get("enum_map").is_some() {
                                rows[index]["enum_map"] = v["enum_map"].clone();
                            }
                        }
                    }
                }
                self.expand_array_dims(elem, &[size / stride], name, addr, depth, rows);
            } else if !dims.is_empty() {
                rows[index]["count"] = json!(dims[0]);
                self.expand_array_dims(elem, &dims, name, addr, depth, rows);
            }
        } else if matches!(dtype.as_str(), "struct" | "union") {
            self.expand_struct_members(node, name, addr, size, depth, rows);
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
            if root.get("enum_map").is_some() {
                row["enum_map"] = root["enum_map"].clone();
            }
            let dtype = root["dtype"].clone();
            row["dtype"] = dtype;
            if !path.is_empty() {
                row["decl_file"] = json!(path);
                row["decl_line"] = json!(line);
            }
            if root["is_ptr"] == true {
                row["is_ptr"] = json!(true);
            }
            if root["is_struct"] == true {
                row["is_struct"] = json!(true);
            }
            for mut field in fields
                .into_iter()
                .take(40000usize.saturating_sub(children.len()))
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
    fn enum_and_bitfield_layouts() {
        let types = Types((
            [
                // 1: unsigned enum MotorState (1 byte)
                (
                    1,
                    (
                        "DW_TAG_enumeration_type",
                        "MotorState".into(),
                        vec![("DW_AT_byte_size", 1)],
                        vec![2, 3],
                    ),
                ),
                (
                    2,
                    (
                        "DW_TAG_enumerator",
                        "IDLE".into(),
                        vec![("DW_AT_const_value", 0)],
                        vec![],
                    ),
                ),
                (
                    3,
                    (
                        "DW_TAG_enumerator",
                        "RUN".into(),
                        vec![("DW_AT_const_value", 2)],
                        vec![],
                    ),
                ),
                // 4: signed enum ErrCode (4 bytes, negative enumerator)
                (
                    4,
                    (
                        "DW_TAG_enumeration_type",
                        "ErrCode".into(),
                        vec![("DW_AT_byte_size", 4)],
                        vec![5, 6],
                    ),
                ),
                (
                    5,
                    (
                        "DW_TAG_enumerator",
                        "ERR_FAIL".into(),
                        vec![("DW_AT_const_value", -1)],
                        vec![],
                    ),
                ),
                (
                    6,
                    (
                        "DW_TAG_enumerator",
                        "ERR_OK".into(),
                        vec![("DW_AT_const_value", 0)],
                        vec![],
                    ),
                ),
                // 7: int32 base, 8: uint32 base
                (
                    7,
                    (
                        "DW_TAG_base_type",
                        "int".into(),
                        vec![("DW_AT_byte_size", 4), ("DW_AT_encoding", 5)],
                        vec![],
                    ),
                ),
                (
                    8,
                    (
                        "DW_TAG_base_type",
                        "unsigned".into(),
                        vec![("DW_AT_byte_size", 4), ("DW_AT_encoding", 7)],
                        vec![],
                    ),
                ),
                // 9: struct with DWARF4/5 data_bit_offset & DWARF2/3 bit_offset bitfields
                (
                    9,
                    (
                        "DW_TAG_structure_type",
                        "Ctrl".into(),
                        vec![("DW_AT_byte_size", 8)],
                        vec![10, 11, 12],
                    ),
                ),
                // en: 1-bit unsigned at data_bit_offset 0
                (
                    10,
                    (
                        "DW_TAG_member",
                        "en".into(),
                        vec![
                            ("DW_AT_type", 8),
                            ("DW_AT_bit_size", 1),
                            ("DW_AT_data_bit_offset", 0),
                        ],
                        vec![],
                    ),
                ),
                // mode: 3-bit enum at data_bit_offset 1
                (
                    11,
                    (
                        "DW_TAG_member",
                        "mode".into(),
                        vec![
                            ("DW_AT_type", 1),
                            ("DW_AT_byte_size", 4),
                            ("DW_AT_bit_size", 3),
                            ("DW_AT_data_bit_offset", 1),
                        ],
                        vec![],
                    ),
                ),
                // trim: DWARF2/3 4-bit signed at byte 4, msb bit_offset 24 => lsb = 32 - 24 - 4 = 4
                (
                    12,
                    (
                        "DW_TAG_member",
                        "trim".into(),
                        vec![
                            ("DW_AT_type", 7),
                            ("DW_AT_byte_size", 4),
                            ("DW_AT_bit_size", 4),
                            ("DW_AT_bit_offset", 24),
                            ("DW_AT_data_member_location", 4),
                        ],
                        vec![],
                    ),
                ),
                // 13: array of 2 MotorState
                (
                    13,
                    (
                        "DW_TAG_array_type",
                        "".into(),
                        vec![("DW_AT_type", 1)],
                        vec![14],
                    ),
                ),
                (
                    14,
                    (
                        "DW_TAG_subrange_type",
                        "".into(),
                        vec![("DW_AT_count", 2)],
                        vec![],
                    ),
                ),
            ]
            .into(),
            vec![],
        ));
        let mut rows = vec![];
        types.expand(4, "err", 0x20000000, 0, &mut rows);
        assert_eq!(rows[0]["dtype"], "i32");
        assert_eq!(rows[0]["enum_map"]["-1"], "ERR_FAIL");
        assert_eq!(rows[0]["enum_map"]["0"], "ERR_OK");

        rows.clear();
        types.expand(9, "ctrl", 0x20000010, 0, &mut rows);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[1]["name"], "ctrl.en");
        assert_eq!(rows[1]["addr"], "0x20000010");
        assert_eq!(rows[1]["dtype"], "u32");
        assert_eq!(rows[1]["bit_offset"], 0);
        assert_eq!(rows[1]["bit_size"], 1);
        assert_eq!(rows[2]["name"], "ctrl.mode");
        assert_eq!(rows[2]["addr"], "0x20000010");
        assert_eq!(rows[2]["bit_offset"], 1);
        assert_eq!(rows[2]["bit_size"], 3);
        assert_eq!(rows[2]["enum_map"]["2"], "RUN");
        assert_eq!(rows[3]["name"], "ctrl.trim");
        assert_eq!(rows[3]["addr"], "0x20000014");
        assert_eq!(rows[3]["dtype"], "i32");
        assert_eq!(rows[3]["bit_offset"], 4);
        assert_eq!(rows[3]["bit_size"], 4);

        rows.clear();
        types.expand(13, "states", 0x20000020, 0, &mut rows);
        assert_eq!(rows[0]["dtype"], "u8");
        assert_eq!(rows[0]["count"], 2);
        assert_eq!(rows[0]["enum_map"]["2"], "RUN");
        assert_eq!(rows[1]["name"], "states[0]");
        assert_eq!(rows[1]["enum_map"]["0"], "IDLE");
    }

    #[test]
    fn pointer_nested_struct_array_2d_and_anon_union() {
        let types = Types((
            [
                // 1: u32
                (
                    1,
                    (
                        "DW_TAG_base_type",
                        "unsigned int".into(),
                        vec![("DW_AT_byte_size", 4), ("DW_AT_encoding", 7)],
                        vec![],
                    ),
                ),
                // 2: float
                (
                    2,
                    (
                        "DW_TAG_base_type",
                        "float".into(),
                        vec![("DW_AT_byte_size", 4), ("DW_AT_encoding", 4)],
                        vec![],
                    ),
                ),
                // 3: inner struct { u32 val; }
                (
                    3,
                    (
                        "DW_TAG_structure_type",
                        "ListItem".into(),
                        vec![("DW_AT_byte_size", 4)],
                        vec![4],
                    ),
                ),
                (
                    4,
                    (
                        "DW_TAG_member",
                        "val".into(),
                        vec![("DW_AT_type", 1), ("DW_AT_data_member_location", 0)],
                        vec![],
                    ),
                ),
                // 5: char[4]
                (
                    5,
                    (
                        "DW_TAG_array_type",
                        "".into(),
                        vec![("DW_AT_type", 6)],
                        vec![7],
                    ),
                ),
                (
                    6,
                    (
                        "DW_TAG_base_type",
                        "unsigned char".into(),
                        vec![("DW_AT_byte_size", 1), ("DW_AT_encoding", 8)],
                        vec![],
                    ),
                ),
                (
                    7,
                    (
                        "DW_TAG_subrange_type",
                        "".into(),
                        vec![("DW_AT_count", 4)],
                        vec![],
                    ),
                ),
                // 8: TCB struct { ListItem item @0; u8 name[4] @4; }
                (
                    8,
                    (
                        "DW_TAG_structure_type",
                        "TCB".into(),
                        vec![("DW_AT_byte_size", 8)],
                        vec![9, 10],
                    ),
                ),
                (
                    9,
                    (
                        "DW_TAG_member",
                        "item".into(),
                        vec![("DW_AT_type", 3), ("DW_AT_data_member_location", 0)],
                        vec![],
                    ),
                ),
                (
                    10,
                    (
                        "DW_TAG_member",
                        "name".into(),
                        vec![("DW_AT_type", 5), ("DW_AT_data_member_location", 4)],
                        vec![],
                    ),
                ),
                // 11: TCB*
                (
                    11,
                    (
                        "DW_TAG_pointer_type",
                        "".into(),
                        vec![("DW_AT_byte_size", 4), ("DW_AT_type", 8)],
                        vec![],
                    ),
                ),
                // 12: float[2][3]
                (
                    12,
                    (
                        "DW_TAG_array_type",
                        "".into(),
                        vec![("DW_AT_type", 2)],
                        vec![13, 14],
                    ),
                ),
                (
                    13,
                    (
                        "DW_TAG_subrange_type",
                        "".into(),
                        vec![("DW_AT_count", 2)],
                        vec![],
                    ),
                ),
                (
                    14,
                    (
                        "DW_TAG_subrange_type",
                        "".into(),
                        vec![("DW_AT_count", 3)],
                        vec![],
                    ),
                ),
                // 15: anonymous union { float x; u32 raw; } inside struct Vec1 { union { ... }; }
                (
                    15,
                    (
                        "DW_TAG_union_type",
                        "".into(),
                        vec![("DW_AT_byte_size", 4)],
                        vec![16, 17],
                    ),
                ),
                (
                    16,
                    (
                        "DW_TAG_member",
                        "x".into(),
                        vec![("DW_AT_type", 2), ("DW_AT_data_member_location", 0)],
                        vec![],
                    ),
                ),
                (
                    17,
                    (
                        "DW_TAG_member",
                        "raw".into(),
                        vec![("DW_AT_type", 1), ("DW_AT_data_member_location", 0)],
                        vec![],
                    ),
                ),
                (
                    18,
                    (
                        "DW_TAG_structure_type",
                        "Vec1".into(),
                        vec![("DW_AT_byte_size", 4)],
                        vec![19],
                    ),
                ),
                (
                    19,
                    (
                        "DW_TAG_member",
                        "".into(),
                        vec![("DW_AT_type", 15), ("DW_AT_data_member_location", 0)],
                        vec![],
                    ),
                ),
            ]
            .into(),
            vec![],
        ));
        let mut rows = vec![];
        types.expand(11, "pxTCB", 0x20001000, 0, &mut rows);
        let item_val = rows.iter().find(|r| r["name"] == "pxTCB->item.val").unwrap();
        assert_eq!(item_val["is_dynamic_ptr"], true);
        assert_eq!(item_val["ptr_root"], "0x20001000");
        assert_eq!(item_val["deref_offsets"], json!([0]));
        let name2 = rows.iter().find(|r| r["name"] == "pxTCB->name[2]").unwrap();
        assert_eq!(name2["deref_offsets"], json!([6]));

        rows.clear();
        types.expand(12, "mat", 0x20002000, 0, &mut rows);
        let cell = rows.iter().find(|r| r["name"] == "mat[1][2]").unwrap();
        assert_eq!(cell["addr"], "0x20002014");
        assert_eq!(cell["dtype"], "f32");

        rows.clear();
        types.expand(18, "v", 0x20003000, 0, &mut rows);
        assert!(rows.iter().any(|r| r["name"] == "v.x" && r["addr"] == "0x20003000"));
        assert!(rows.iter().any(|r| r["name"] == "v.raw" && r["addr"] == "0x20003000"));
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
