//! Import model geometry without extracting archive members onto disk.
use crate::ffi::{MeshBatch, MeshFace};
use serde_json::{json, Value};
use std::{collections::HashMap, io::Read, path::Path};
use std::{fs, io::Write, path::PathBuf};
type Point = [f64; 3];
type Face = [Point; 3];
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MAX_POSE_OBJECTS: usize = 30;
const MAX_TOTAL_TRIANGLES: usize = 600_000;
const MAX_BYTES: u64 = 512 * 1024 * 1024;
const MAX_FACES: usize = 15_000_000;

fn stl(data: &[u8]) -> Result<Vec<Face>> {
    if data.len() >= 84 {
        let count = u32::from_le_bytes(data[80..84].try_into()?) as usize;
        if count <= MAX_FACES && data.len() == 84 + count * 50 {
            return Ok(data[84..]
                .as_chunks::<50>()
                .0
                .iter()
                .map(|rec| {
                    std::array::from_fn(|i| {
                        std::array::from_fn(|j| {
                            let start = 12 + i * 12 + j * 4;
                            f32::from_le_bytes(rec[start..start + 4].try_into().unwrap()) as f64
                        })
                    })
                })
                .collect());
        }
    }
    let mut faces = vec![];
    let mut points = [[0.; 3]; 3];
    let mut n = 0;
    for line in std::str::from_utf8(data)?.lines() {
        let mut fields = line.split_whitespace();
        if fields.next() != Some("vertex") {
            continue;
        }
        for v in &mut points[n] {
            *v = fields.next().ok_or("missing coordinate")?.parse()?;
        }
        n += 1;
        if n == 3 {
            if faces.len() >= MAX_FACES {
                return Err("too many triangles".into());
            }
            faces.push(points);
            n = 0;
        }
    }
    if n != 0 {
        return Err("incomplete STL triangle".into());
    }
    Ok(faces)
}

type Rgb = [u8; 3];
#[derive(Debug, PartialEq)]
struct Triangle(Face, Option<Rgb>);

fn rgb(text: &str) -> Option<Rgb> {
    let v = u32::from_str_radix(text.trim().trim_start_matches('#').get(..6)?, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

fn slicer_colors(palette: &[Option<Rgb>], model: &str) -> HashMap<String, Rgb> {
    let mut out = HashMap::new();
    let Ok(doc) = roxmltree::Document::parse(model) else {
        return out;
    };
    for obj in doc.descendants().filter(|n| n.has_tag_name("object")) {
        let Some(id) = obj.attribute("id") else {
            continue;
        };
        if let Some(c) = obj
            .descendants()
            .find(|n| n.has_tag_name("metadata") && n.attribute("key") == Some("extruder"))
            .and_then(|n| n.attribute("value").unwrap_or("1").parse::<usize>().ok())
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| *palette.get(i)?)
        {
            out.insert(id.to_owned(), c);
        }
    }
    out
}

fn part_path(parent: &str, path: &str) -> Result<String> {
    let mut bytes = path.bytes();
    let mut decoded = Vec::new();
    while let Some(b) = bytes.next() {
        decoded.push(if b == b'%' {
            let mut digit = || {
                bytes
                    .next()
                    .and_then(|v| (v as char).to_digit(16))
                    .ok_or("bad URL escape")
            };
            (digit()? * 16 + digit()?) as u8
        } else {
            b
        });
    }
    let path = String::from_utf8(decoded)?;
    if path.contains(['\\', ':', '\0'])
        || path.starts_with("//")
        || path.split('/').any(|p| p == "..")
    {
        return Err("unsafe 3MF path".into());
    }
    let clean = path
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect::<Vec<_>>()
        .join("/");
    let full = match parent.rsplit_once('/') {
        Some((dir, _))
            if !path.starts_with('/') && !clean.to_ascii_lowercase().starts_with("3d/") =>
        {
            format!("{dir}/{clean}")
        }
        _ => clean,
    };
    if !full.to_ascii_lowercase().ends_with(".model") {
        return Err("invalid model path".into());
    }
    Ok(full)
}

const ROOT: &str = "3D/3dmodel.model";
#[derive(Default, Clone)]
struct Link {
    id: u32,
    path: Option<String>,
    matrix: Option<[f64; 12]>,
}
struct Indexed {
    vertices: [u32; 3],
    pid: u32,
    index: u32,
    paint: Option<u8>,
}
#[derive(Default)]
struct Object {
    points: Vec<Point>,
    triangles: Vec<Indexed>,
    children: Vec<Link>,
    pid: u32,
    index: u32,
}
#[derive(Default)]
struct Part {
    objects: HashMap<u32, Object>,
    palettes: HashMap<u32, Vec<Option<Rgb>>>,
    items: Vec<Link>,
    order: Vec<u32>,
}
#[derive(Default)]
struct Counts {
    vertices: usize,
    faces: usize,
    links: usize,
}

// Bambu encodes leaves from right to left. Split nodes have nonzero low bits.
// We render a single color per face, so use the first painted leaf.
fn paint_index(value: &str) -> Option<u8> {
    let mut digits = value.chars().rev();
    while let Some(c) = digits.next() {
        match c.to_digit(16)? {
            4 => return Some(0),
            8 => return Some(1),
            12 => return Some(2 + digits.next()?.to_digit(16)? as u8),
            _ => {}
        }
    }
    None
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or_default()
}

// Reuse a single tag buffer and borrow attribute values from it, including
// when the ZIP reader splits a tag across multiple compressed blocks.
fn scan(reader: impl Read, counts: &mut Counts) -> Result<Part> {
    use std::io::{BufRead, BufReader};
    let mut input = BufReader::with_capacity(128 * 1024, reader);
    let mut buf = Vec::with_capacity(256);
    let mut part = Part::default();
    let mut object = None;
    let mut palette = None;

    loop {
        buf.clear();
        if input.skip_until(b'<')? == 0 || input.fill_buf()?.is_empty() {
            break;
        }
        loop {
            if (&mut input)
                .take(1024 * 1024 + 1)
                .read_until(b'>', &mut buf)?
                == 0
                || buf.len() > 1024 * 1024
                || buf.last() != Some(&b'>')
            {
                return Err("invalid 3MF tag".into());
            }
            if buf.starts_with(b"!--") && !buf.ends_with(b"-->")
                || buf.starts_with(b"![CDATA[") && !buf.ends_with(b"]]>")
            {
                continue;
            }
            break;
        }
        let tag = std::str::from_utf8(&buf[..buf.len() - 1])?;
        if tag.starts_with(['!', '?']) {
            continue;
        }
        if let Some(end) = tag.strip_prefix('/') {
            match local(end.trim()) {
                "object" => object = None,
                "colorgroup" | "basematerials" => palette = None,
                _ => {}
            }
            continue;
        }
        let tag = tag.trim_end_matches('/').trim_end();
        let (name, mut rest) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        let name = local(name);
        if !matches!(
            name,
            "object"
                | "vertex"
                | "triangle"
                | "component"
                | "item"
                | "basematerials"
                | "colorgroup"
                | "base"
                | "color"
        ) {
            continue;
        }
        let mut attrs = [("", ""); 32];
        let mut n = 0;
        while !rest.trim_start().is_empty() {
            let (key, value) = rest.split_once('=').ok_or("invalid attribute")?;
            let value = value.trim_start();
            let quote = value.as_bytes().first().copied().ok_or("missing quote")?;
            if !matches!(quote, b'"' | b'\'') {
                return Err("invalid attribute quote".into());
            }
            let (v, tail) = value[1..]
                .split_once(quote as char)
                .ok_or("unfinished attribute")?;
            if n == attrs.len() {
                return Err("too many attributes".into());
            }
            attrs[n] = (local(key.trim()), v);
            n += 1;
            rest = tail;
        }
        let attr = |k: &str| {
            attrs[..n]
                .iter()
                .find(|(key, _)| *key == k)
                .map(|(_, v)| *v)
        };
        let required = |k: &str| attr(k).ok_or("missing 3MF attribute");
        let number = |k: &str| attr(k).and_then(|s| s.parse::<u32>().ok());
        match name {
            "object" => {
                let id = required("id")?.parse()?;
                if part.order.len() >= 10000 || part.objects.contains_key(&id) {
                    return Err("invalid object table".into());
                }
                part.order.push(id);
                part.objects.insert(
                    id,
                    Object {
                        pid: number("pid").unwrap_or(0),
                        index: number("pindex").unwrap_or(0),
                        ..Default::default()
                    },
                );
                object = Some(id);
            }
            "basematerials" | "colorgroup" => palette = Some(required("id")?.parse()?),
            "base" | "color" => {
                if let Some(id) = palette {
                    part.palettes
                        .entry(id)
                        .or_default()
                        .push(attr("displaycolor").or_else(|| attr("color")).and_then(rgb));
                }
            }
            "component" | "item" => {
                counts.links += 1;
                if counts.links > 10000 {
                    return Err("3MF component limit".into());
                }
                let mut link = Link {
                    id: required("objectid")?.parse()?,
                    path: attr("path").map(|s| s.replace("&amp;", "&")),
                    matrix: None,
                };
                if let Some(s) = attr("transform") {
                    let m = s
                        .split_whitespace()
                        .map(str::parse)
                        .collect::<std::result::Result<Vec<f64>, _>>()?;
                    link.matrix = Some(m.try_into().map_err(|_| "invalid 3MF transform")?);
                }
                if name == "item" {
                    part.items.push(link)
                } else {
                    part.objects
                        .get_mut(&object.ok_or("orphan component")?)
                        .unwrap()
                        .children
                        .push(link)
                }
            }
            "vertex" | "triangle" => {
                let obj = part.objects.get_mut(&object.ok_or("orphan mesh")?).unwrap();
                if name == "vertex" {
                    counts.vertices += 1;
                    if counts.vertices > MAX_FACES * 4 {
                        return Err("3MF vertex limit".into());
                    }
                    obj.points.push([
                        required("x")?.parse()?,
                        required("y")?.parse()?,
                        required("z")?.parse()?,
                    ]);
                } else {
                    counts.faces += 1;
                    if counts.faces > MAX_FACES {
                        return Err("too many triangles".into());
                    }
                    obj.triangles.push(Indexed {
                        vertices: [
                            required("v1")?.parse()?,
                            required("v2")?.parse()?,
                            required("v3")?.parse()?,
                        ],
                        pid: number("pid").unwrap_or(obj.pid),
                        index: number("p1").unwrap_or(obj.index),
                        paint: attr("paint_color").and_then(paint_index),
                    });
                }
            }
            _ => {}
        }
    }
    Ok(part)
}

fn render(
    parts: &HashMap<String, Part>,
    root: &str,
    colors: &HashMap<String, Rgb>,
    filaments: &[Option<Rgb>],
) -> Result<Vec<Triangle>> {
    let doc = parts.get(root).ok_or("missing 3MF model")?;
    let mut items = doc.items.clone();
    if items.is_empty() {
        items.extend(doc.order.iter().map(|&id| Link {
            id,
            ..Default::default()
        }))
    }
    let mut pending: Vec<_> = items
        .into_iter()
        .rev()
        .map(|item| (root.to_owned(), item, Vec::new(), None))
        .collect();
    let mut faces = vec![];
    let mut visits = 0;
    let mut vertex_budget = MAX_FACES * 4;
    while let Some((mut name, item, mut transforms, inherited)) = pending.pop() {
        visits += 1;
        if visits > 10000 || transforms.len() > 8 {
            return Err("3MF component limit".into());
        }
        let id = item.id;
        if let Some(path) = item.path {
            name = part_path(&name, &path)?.to_ascii_lowercase()
        } else if !parts[&name].objects.contains_key(&id) {
            let mut matches = parts.iter().filter(|(_, p)| p.objects.contains_key(&id));
            if let Some((other, _)) = matches.next() {
                if matches.next().is_some() {
                    return Err("ambiguous object id".into());
                }
                name = other.clone();
            }
        }
        let part = parts.get(&name).ok_or("missing 3MF part")?;
        let obj = part.objects.get(&id).ok_or("unresolved 3MF object")?;
        let fallback = colors.get(&id.to_string()).copied().or(inherited);
        transforms.push(item.matrix);
        if pending.len() + obj.children.len() > 10000 {
            return Err("3MF component limit".into());
        }
        pending.extend(
            obj.children
                .iter()
                .rev()
                .map(|link| (name.clone(), link.clone(), transforms.clone(), fallback)),
        );
        vertex_budget = vertex_budget
            .checked_sub(obj.points.len())
            .ok_or("3MF vertex limit")?;
        if faces.len() + obj.triangles.len() > MAX_FACES {
            return Err("too many triangles".into());
        }
        let mut points = std::borrow::Cow::Borrowed(&obj.points);
        for m in transforms.iter().rev().flatten() {
            for p in points.to_mut() {
                *p = std::array::from_fn(|i| {
                    p[0] * m[i] + p[1] * m[i + 3] + p[2] * m[i + 6] + m[i + 9]
                });
            }
        }
        faces.reserve(obj.triangles.len());
        for t in &obj.triangles {
            let color = t
                .paint
                .and_then(|i| *filaments.get(i as usize)?)
                .or_else(|| {
                    if t.pid == 0 {
                        return None;
                    }
                    *part
                        .palettes
                        .get(&t.pid)
                        .or_else(|| doc.palettes.get(&t.pid))?
                        .get(t.index as usize)?
                })
                .or(fallback)
                .unwrap_or([128, 140, 165]);
            let point = |i: u32| {
                points
                    .get(i as usize)
                    .copied()
                    .ok_or("invalid vertex index")
            };
            let [a, b, c] = t.vertices;
            faces.push(Triangle([point(a)?, point(b)?, point(c)?], Some(color)));
        }
    }
    Ok(faces)
}

#[cfg(test)]
fn assemble(xml: &HashMap<String, String>, colors: &HashMap<String, Rgb>) -> Result<Vec<Triangle>> {
    let mut parts = HashMap::new();
    let mut counts = Counts::default();
    for (name, data) in xml {
        parts.insert(
            name.to_ascii_lowercase(),
            scan(data.as_bytes(), &mut counts)?,
        );
    }
    render(&parts, &ROOT.to_ascii_lowercase(), colors, &[])
}

fn read_archive(file: fs::File) -> Result<Vec<Triangle>> {
    let mut zip = zip::ZipArchive::new(file)?;
    let mut parts = HashMap::new();
    let mut budget = 2u64 * 1024 * 1024 * 1024;
    let mut counts = Counts::default();
    let (mut project, mut model, mut rels) = (String::new(), String::new(), String::new());
    let mut first = None;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name().trim_start_matches('/').to_ascii_lowercase();
        let size = entry.size();
        let mut reader = (&mut entry).take(size.saturating_add(1));
        let dest = match name.as_str() {
            "metadata/project_settings.config" => &mut project,
            "metadata/model_settings.config" => &mut model,
            "_rels/.rels" => &mut rels,
            _ if name.ends_with(".model") => {
                if parts.len() >= 1024 || size > budget {
                    return Err("3MF model budget exceeded".into());
                }
                let key = part_path("", &name)?.to_ascii_lowercase();
                first.get_or_insert_with(|| key.clone());
                if parts.contains_key(&key) {
                    return Err("duplicate 3MF part".into());
                }
                parts.insert(key, scan(&mut reader, &mut counts)?);
                if reader.limit() != 1 {
                    return Err("invalid model length".into());
                }
                budget -= size;
                continue;
            }
            _ => continue,
        };
        if size > 16 * 1024 * 1024
            || size > budget
            || !dest.is_empty()
            || reader.read_to_string(dest)? as u64 != size
        {
            return Err("invalid 3MF metadata".into());
        }
        budget -= size;
    }
    let mut root = ROOT.to_ascii_lowercase();
    if !parts.contains_key(&root) {
        root = roxmltree::Document::parse(&rels)
            .ok()
            .and_then(|doc| {
                doc.descendants()
                    .filter(|n| n.has_tag_name("Relationship"))
                    .filter_map(|n| part_path("", n.attribute("Target")?).ok())
                    .map(|s| s.to_ascii_lowercase())
                    .find(|s| parts.contains_key(s))
            })
            .or(first)
            .ok_or("missing model")?;
    }
    let settings = serde_json::from_str::<Value>(&project).unwrap_or_default();
    let filaments: Vec<_> = settings["filament_colour"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| v.as_str().and_then(rgb))
        .collect();
    render(
        &parts,
        &root,
        &slicer_colors(&filaments, &model),
        &filaments,
    )
}
fn normalize(faces: Vec<Triangle>, limit: usize) -> Result<Vec<Triangle>> {
    if faces.is_empty() || limit == 0 {
        return Err("empty mesh".into());
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in faces.iter().flat_map(|f| &f.0) {
        for i in 0..3 {
            if !p[i].is_finite() {
                return Err("non-finite vertex".into());
            }
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let span = (0..3).map(|i| hi[i] - lo[i]).fold(0., f64::max);
    if !span.is_finite() || span <= 1e-9 {
        return Err("invalid mesh bounds".into());
    }
    let centered =
        |p: Point| std::array::from_fn(|i| ((p[i] - lo[i]) - (hi[i] - lo[i]) * 0.5) / span);
    if faces.len() <= limit {
        return Ok(faces
            .into_iter()
            .map(|f| Triangle(f.0.map(centered), f.1))
            .collect());
    }
    // Collapse every occurrence of a shared vertex to the same centroid.
    // Drop degenerate triangles rather than removing arbitrary surface patches.
    let grids = [64usize, 48, 40, 32, 24, 20, 16, 12, 10, 8, 6, 4, 2, 1];
    let scale: Point = std::array::from_fn(|i| 1. / (hi[i] - lo[i]).max(1e-9));
    let valid = |[a, b, c]: [usize; 3]| a != b && a != c && b != c;
    let step = if faces.len() > 40000 {
        faces.len() / 20000
    } else {
        1
    };
    for grid in grids {
        let base = grid + 1;
        let key = |p: Point| {
            let q =
                |i: usize| (((p[i] - lo[i]) * scale[i] * grid as f64).round() as usize).min(grid);
            (q(0) * base + q(1)) * base + q(2)
        };
        if step > 1
            && grid > 1
            && faces
                .iter()
                .step_by(step)
                .filter(|f| valid(f.0.map(key)))
                .count()
                * step
                > limit * 5 / 4
        {
            continue;
        }
        let mut cells = vec![([0.; 3], 0.); base.pow(3)];
        let mut kept = Vec::new();
        for f in &faces {
            let keys = f.0.map(key);
            if valid(keys) {
                kept.push((keys, f.1));
                if kept.len() > limit {
                    break;
                }
            }
            for (k, p) in keys.into_iter().zip(f.0) {
                let (sum, n) = &mut cells[k];
                for (x, y) in sum.iter_mut().zip(centered(p)) {
                    *x += y
                }
                *n += 1.;
            }
        }
        if !kept.is_empty() && kept.len() <= limit {
            return Ok(kept
                .into_iter()
                .map(|(keys, color)| {
                    Triangle(
                        keys.map(|k| {
                            let (sum, n) = cells[k];
                            sum.map(|x| x / n)
                        }),
                        color,
                    )
                })
                .collect());
        }
    }
    Err("cannot simplify mesh within triangle budget".into())
}

fn parse(path: &Path, limit: usize) -> Result<Vec<Triangle>> {
    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() || file.metadata()?.len() > MAX_BYTES {
        return Err("invalid model file size".into());
    }
    let faces = match path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "stl" => {
            let mut data = vec![];
            file.take(MAX_BYTES + 1).read_to_end(&mut data)?;
            stl(&data)?.into_iter().map(|f| Triangle(f, None)).collect()
        }
        "3mf" => read_archive(file)?,
        _ => return Err("expected STL or 3MF".into()),
    };
    normalize(faces, limit)
}

impl From<Triangle> for MeshFace {
    fn from(Triangle(p, c): Triangle) -> Self {
        let delta = |i: usize| -> Point { std::array::from_fn(|k| p[i][k] - p[0][k]) };
        let (a, b) = (delta(1), delta(2));
        let n = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let len = n.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-30);
        Self {
            vertices: std::array::from_fn(|i| p[i / 3][i % 3] as f32),
            normal: n.map(|x| (x / len) as f32),
            rgba: c.map_or([0; 4], |[r, g, b]| [r, g, b, 255]),
        }
    }
}

// Stable FNV-1a for cache filenames and accidental corruption detection.
fn checksum(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf29ce484222325, |v, &b| {
        (v ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}
fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("livedebug/mesh_cache")
}
fn cache_path(dir: &Path, path: &Path, limit: usize) -> Result<PathBuf> {
    let path = path.canonicalize()?;
    let meta = path.metadata()?;
    let mut key = path.as_os_str().as_encoded_bytes().to_vec();
    key.extend(
        meta.modified()?
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
            .to_le_bytes(),
    );
    key.extend(meta.len().to_le_bytes());
    key.extend((limit as u64).to_le_bytes());
    Ok(dir.join(format!("{:016x}.bin", checksum(&key))))
}
const MAGIC: &[u8; 8] = b"LDMESH\x02\0";
const RECORD: usize = 52; // three xyz vertices, one normal and one RGBA per face
fn read_cache(path: &Path, limit: usize) -> Result<Vec<MeshFace>> {
    let mut data = vec![];
    fs::File::open(path)?
        .take((limit * RECORD + 29) as u64)
        .read_to_end(&mut data)?;
    if !data.starts_with(MAGIC) || data.len() < 28 {
        return Err("bad header".into());
    }
    let count = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize;
    let n = count(12);
    if n == 0
        || n > limit
        || count(8) != 3 * n
        || count(16) != n
        || data.len() != 28 + n * RECORD
        || checksum(&data[28..]).to_le_bytes() != data[20..28]
    {
        return Err("invalid cache".into());
    }
    data[28..]
        .as_chunks::<RECORD>()
        .0
        .iter()
        .map(|rec| {
            let f = |i: usize| f32::from_le_bytes(rec[i * 4..i * 4 + 4].try_into().unwrap());
            let face = MeshFace {
                vertices: std::array::from_fn(f),
                normal: std::array::from_fn(|i| f(i + 9)),
                rgba: rec[48..].try_into()?,
            };
            if !face
                .vertices
                .iter()
                .chain(&face.normal)
                .all(|x| x.abs() <= 1.)
                || !matches!(face.rgba[3], 0 | 255)
            {
                return Err("invalid cached face".into());
            }
            Ok(face)
        })
        .collect()
}
fn write_cache(path: &Path, faces: &[MeshFace]) -> Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut data = Vec::with_capacity(28 + faces.len() * RECORD);
    data.extend(MAGIC);
    let n = faces.len() as u32;
    for v in [3 * n, n, n] {
        data.extend(v.to_le_bytes())
    }
    data.extend([0; 8]);
    for face in faces {
        for v in face.vertices.iter().chain(&face.normal) {
            data.extend(v.to_le_bytes());
        }
        data.extend(face.rgba);
    }
    let digest = checksum(&data[28..]);
    data[20..28].copy_from_slice(&digest.to_le_bytes());
    fs::create_dir_all(path.parent().ok_or("missing cache directory")?)?;
    let tmp = path.with_extension(format!(
        "{}.{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = fs::File::create_new(&tmp)?;
    let result = file.write_all(&data);
    drop(file);
    if let Err(e) = result.and_then(|_| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}
fn load(dir: &Path, path: &Path, limit: usize) -> Result<Vec<MeshFace>> {
    if limit == 0 {
        return Err("triangle budget exhausted".into());
    }
    let cache = cache_path(dir, path, limit).ok();
    if let Some(faces) = cache.as_ref().and_then(|p| read_cache(p, limit).ok()) {
        return Ok(faces);
    }
    let faces = parse(path, limit)?
        .into_iter()
        .map(MeshFace::from)
        .collect::<Vec<_>>();
    if let Some(p) = cache {
        let _ = write_cache(&p, &faces);
    }
    Ok(faces)
}

pub fn load_meshes(source: &str, windows: &str) -> MeshBatch {
    load_batch(source, windows, &cache_dir())
}

fn load_batch(source: &str, windows: &str, dir: &Path) -> MeshBatch {
    load_batch_with_budget(source, windows, dir, MAX_TOTAL_TRIANGLES)
}

fn load_batch_with_budget(
    source: &str,
    windows: &str,
    dir: &Path,
    mut remaining: usize,
) -> MeshBatch {
    let rows = serde_json::from_str::<Vec<Value>>(windows).unwrap_or_default();
    let base = Path::new(source).parent().unwrap_or(Path::new("."));
    let mut buffer = vec![];
    let mut meshes = json!({});
    let mut slices = HashMap::new();
    for (i, w) in rows.iter().enumerate() {
        if w["kind"] != "pose" {
            continue;
        }
        for (j, obj) in w["state"]["pose_objects"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_POSE_OBJECTS)
            .enumerate()
        {
            if obj["model"] != "文件" {
                continue;
            }
            let path = crate::project::resolve(base, obj["file"].as_str().unwrap_or_default());
            let requested_limit = obj["max_tris"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .or_else(|| obj["max_tris"].as_u64().map(|v| v as usize))
                .unwrap_or(8000usize)
                .clamp(1, 50000);
            let key = format!("{i}/{j}");
            let model = (path, requested_limit);
            let (first, count) = if let Some(&slice) = slices.get(&model) {
                slice
            } else {
                match load(dir, &model.0, requested_limit.min(remaining)) {
                    Ok(faces) => {
                        let slice = (buffer.len(), faces.len());
                        remaining -= faces.len();
                        buffer.extend(faces);
                        slices.insert(model, slice);
                        slice
                    }
                    Err(e) => {
                        meshes[key] = json!({"error":format!("{} · {e}",model.0.display())});
                        continue;
                    }
                }
            };
            meshes[key] = json!({"first":first,"count":count});
        }
    }
    MeshBatch {
        metadata: meshes.to_string(),
        faces: buffer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streamed_grid_with_painted_faces() -> Result<()> {
        let mut xml = Vec::new();
        write!(xml, "<model><object id='1'><mesh><vertices>")?;
        for y in 0..=160 {
            for x in 0..=160 {
                write!(xml, "<vertex x='{x}' y='{y}' z='0'/>")?;
            }
        }
        write!(xml, "</vertices><triangles>")?;
        for y in 0..160 {
            for x in 0..160 {
                let a = y * 161 + x;
                for (b, c, paint) in [(a + 1, a + 162, "4"), (a + 162, a + 161, "8")] {
                    write!(
                        xml,
                        "<triangle v1='{a}' v2='{b}' v3='{c}' paint_color='{paint}'/>"
                    )?;
                }
            }
        }
        writeln!(xml, "</triangles></mesh></object></model>")?;
        let dir = std::env::temp_dir().join(format!("ld-stream-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let path = dir.join("grid.3mf");
        let mut zip = zip::ZipWriter::new(fs::File::create(&path)?);
        for (name, data) in [
            ("unused.model", b"<model/>".as_slice()),
            ("3D/Objects/Big Grid.model",xml.as_slice()),
            ("3d/Assembly.MODEL",b"<model><object id='2'><components><component objectid='1' p:path='/3D/objects/big%20grid.model'/></components></object><build><item objectid='2'/></build></model>"),
            ("_rels/.rels",b"<Relationships><Relationship Target='/3D/Assembly.model'/></Relationships>"),
            ("Metadata/project_settings.config",br##"{"filament_colour":["#ff0000","#0000ff"]}"##),
        ] {
            zip.start_file(name,zip::write::SimpleFileOptions::default())?;
            zip.write_all(data)?;
        }
        drop(zip.finish()?);
        let faces = load(&dir, &path, 8000)?;
        assert!(faces.len() <= 8000);
        for color in [[255, 0, 0, 255], [0, 0, 255, 255]] {
            assert!(faces.iter().any(|f| f.rgba == color));
        }
        assert_eq!(read_cache(&cache_path(&dir, &path, 8000)?, 8000)?, faces);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn component_encoding_and_paint_fallback() -> Result<()> {
        assert_eq!(
            part_path(ROOT, "Objects/a%20b.model")?,
            "3D/Objects/a b.model"
        );
        assert!(part_path(ROOT, "%2E%2e%2fpart.model").is_err());
        assert_eq!(paint_index("0C"), Some(2));
        assert_eq!(paint_index("1C"), Some(3));
        assert_eq!(paint_index("8883"), Some(1));
        assert_eq!(paint_index("0"), None);
        assert_eq!(paint_index("invalid"), None);
        Ok(())
    }

    #[test]
    fn offline_mesh_samples() -> Result<()> {
        if let Some(paths) = std::env::var_os("LIVEDEBUG_MESH_SAMPLES") {
            for path in std::env::split_paths(&paths) {
                let start = std::time::Instant::now();
                let faces = parse(&path, 8000)?;
                println!(
                    "{}: {} faces in {:?}",
                    path.display(),
                    faces.len(),
                    start.elapsed()
                );
                assert!(!faces.is_empty() && faces.len() <= 8000);
            }
        }
        Ok(())
    }
    #[test]
    fn reload_preserves_window_and_object_slots() {
        let dir = std::env::temp_dir().join(format!("ld-mesh-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("零件.stl"),"solid\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 4 0 0\nvertex 0 2 0\nendloop\nendfacet\nendsolid").unwrap();
        let windows = json!([null,{"kind":"pose","state":{"pose_objects":[
            {"model":"球"},{"model":"文件","file":"零件.stl"},{"model":"文件","file":"missing.3mf"}
        ]}}]);
        let result = load_batch(
            dir.join("test.livedebug").to_str().unwrap(),
            &windows.to_string(),
            &dir,
        );
        std::fs::remove_dir_all(dir).unwrap();
        let meshes: Value = serde_json::from_str(&result.metadata).unwrap();
        assert_eq!(meshes.as_object().unwrap().len(), 2);
        assert_eq!(meshes["1/1"], json!({"first":0,"count":1}));
        assert_eq!(result.faces[0].normal, [0., 0., 1.]);
        assert_eq!(result.faces[0].rgba, [0; 4]);
        assert!(meshes["1/2"]["error"].is_string());
    }

    #[test]
    fn batch_limits_objects_and_reuses_successful_slices() -> Result<()> {
        assert_eq!(MAX_TOTAL_TRIANGLES, 600_000);
        let dir = std::env::temp_dir().join(format!("ld-batch-{}", std::process::id()));
        fs::create_dir(&dir)?;
        fs::write(
            dir.join("part.stl"),
            "vertex 0 0 0\nvertex 4 0 0\nvertex 0 2 0\n",
        )?;
        let source = dir.join("test.livedebug");
        let source = source.to_str().unwrap();
        let file = json!({"model":"文件","file":"part.stl","max_tris":50000});
        let mut objects = vec![json!({"model":"球"}); 29];
        objects.extend([file.clone(), file.clone()]);
        let windows = json!([{"kind":"pose","state":{"pose_objects":objects}}]);
        let batch = load_batch(source, &windows.to_string(), &dir);
        let meshes: Value = serde_json::from_str(&batch.metadata)?;
        assert_eq!(meshes, json!({"0/29":{"first":0,"count":1}}));

        let mut duplicate = file.clone();
        duplicate["max_tris"] = json!("50001");
        let mut other = file.clone();
        other["max_tris"] = json!(8000);
        let windows = json!([{"kind":"pose","state":{"pose_objects":[file,duplicate,other,file]}}]);
        let batch = load_batch_with_budget(source, &windows.to_string(), &dir, 2);
        fs::remove_dir_all(dir)?;
        let meshes: Value = serde_json::from_str(&batch.metadata)?;
        assert_eq!(batch.faces.len(), 2);
        assert_eq!(meshes["0/0"], json!({"first":0,"count":1}));
        assert_eq!(meshes["0/1"], meshes["0/0"]);
        assert_eq!(meshes["0/2"], json!({"first":1,"count":1}));
        assert_eq!(meshes["0/3"], meshes["0/0"]);
        Ok(())
    }

    #[test]
    fn binary_and_ascii_stl_match() {
        let mut bytes = vec![0; 134];
        bytes[..5].copy_from_slice(b"solid");
        bytes[80] = 1;
        bytes[108..112].copy_from_slice(&4f32.to_le_bytes());
        bytes[124..128].copy_from_slice(&2f32.to_le_bytes());
        let ascii=b"solid a\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 4 0 0\nvertex 0 2 0\nendloop\nendfacet\nendsolid";
        let faces = stl(&bytes).unwrap();
        assert_eq!(faces, stl(ascii).unwrap());
        assert_eq!(
            normalize(vec![Triangle(faces[0], None)], 1).unwrap()[0].0[2],
            [-0.5, 0.25, 0.]
        );
        assert!(stl(&bytes[..130]).is_err());
        assert!(normalize(vec![Triangle([[f64::NAN; 3]; 3], None)], 1).is_err());
    }
    #[test]
    fn planar_grid_reduces_without_holes() {
        let mut faces = Vec::new();
        for x in 0..20 {
            for y in 0..20 {
                let (x, y) = (x as f64, y as f64);
                let [a, b, c, d] = [
                    [x, y, 0.],
                    [x + 1., y, 0.],
                    [x + 1., y + 1., 0.],
                    [x, y + 1., 0.],
                ];
                faces.extend([
                    Triangle([a, b, c], Some([1, 2, 3])),
                    Triangle([a, c, d], Some([4, 5, 6])),
                ]);
            }
        }
        let reduced = normalize(faces, 100).unwrap();
        assert!(reduced.len() <= 100);
        for Triangle([a, b, _], color) in &reduced {
            assert_eq!(
                *color,
                Some(if (a[1] - b[1]).abs() < 0.04 {
                    [1, 2, 3]
                } else {
                    [4, 5, 6]
                })
            );
        }
        let area: f64 = reduced
            .iter()
            .map(|Triangle([a, b, c], _)| {
                ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.
            })
            .sum();
        assert!(area > 0.75 && area <= 1.);
    }
    #[test]
    fn assembly_and_bounds() {
        let xml = r#"<model><resources><object id="1"><mesh><vertices>
        <vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/>
        </vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>
        <object id="2"><components><component objectid="1" transform="1 0 0 0 1 0 0 0 1 3 0 0"/></components></object>
        </resources><build><item objectid="2" transform="0 1 0 -1 0 0 0 0 1 0 0 0"/></build></model>"#;
        let model = |s: &str| {
            assemble(
                &HashMap::from([(ROOT.to_owned(), s.to_owned())]),
                &HashMap::new(),
            )
        };
        let faces = model(xml).unwrap();
        assert_eq!(faces[0].0[1], [0., 4., 0.]);
        assert!(model(&xml.replace("v3=\"2\"", "v3=\"8\"")).is_err());
        assert!(
            model(&xml.replace("component objectid=\"1\"", "component objectid=\"2\"")).is_err()
        );
    }

    #[test]
    fn multipart_materials_and_native_buffer() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("ld-parts-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let path = dir.join("parts.3mf");
        let root = r#"<model xmlns:p="urn:p"><resources><object id="8"><components>
        <component objectid="2" p:path="/3D/Objects/part.model" transform="1 0 0 0 1 0 0 0 1 5 0 0"/>
        </components></object></resources><build><item objectid="8"/></build></model>"#;
        let part = r##"<model xmlns:m="urn:m"><resources>
        <basematerials id="3"><base displaycolor="#123456"/><base displaycolor="#abcdefFF"/></basematerials>
        <m:colorgroup id="4"><m:color color="#fa0055"/></m:colorgroup>
        <object id="2" pid="3" pindex="1"><mesh><vertices>
        <vertex x="0" y="0" z="0"/><vertex x="2" y="0" z="0"/><vertex x="0" y="2" z="0"/>
        </vertices><triangles>
        <triangle v1="0" v2="1" v3="2"/><triangle v1="0" v2="1" v3="2" p1="0"/>
        <triangle v1="0" v2="1" v3="2" pid="4" p1="0"/><triangle v1="0" v2="1" v3="2" pid="9"/>
        </triangles></mesh></object></resources></model>"##;
        let mut zip = zip::ZipWriter::new(fs::File::create(&path)?);
        for (name, data) in [
            (ROOT, root),
            ("3D/Objects/part.model", part),
            (
                "Metadata/project_settings.config",
                r##"{"filament_colour":["#abcdef","#010203"]}"##,
            ),
            (
                "Metadata/model_settings.config",
                r#"<config><object id="8"><metadata key="extruder" value="2"/></object></config>"#,
            ),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())?;
            zip.write_all(data.as_bytes())?;
        }
        drop(zip.finish()?);
        let faces = load(&dir, &path, 4)?;
        assert_eq!(
            faces.iter().map(|f| f.rgba).collect::<Vec<_>>(),
            [
                [171, 205, 239, 255],
                [18, 52, 86, 255],
                [250, 0, 85, 255],
                [1, 2, 3, 255]
            ]
        );
        assert_eq!(faces[0].normal, [0., 0., 1.]);
        assert_eq!(
            faces[0].vertices,
            [-0.5, -0.5, 0., 0.5, -0.5, 0., -0.5, 0.5, 0.]
        );
        assert_eq!(read_cache(&cache_path(&dir, &path, 4)?, 4)?, faces);
        let mut parts = HashMap::from([
            (ROOT.to_owned(), root.to_owned()),
            ("3D/Objects/part.model".to_owned(), part.to_owned()),
        ]);
        assert_eq!(assemble(&parts, &HashMap::new())?[0].0[0][0], 5.);
        for bad in [
            "../part.model",
            "/3D/../Objects/part.model",
            "/3D/%2e%2e/a.model",
            "file:///3D/foo.model",
            "..\\part.model",
        ] {
            parts.insert(ROOT.to_owned(), root.replace("/3D/Objects/part.model", bad));
            assert!(assemble(&parts, &HashMap::new()).is_err());
            assert!(part_path(ROOT, bad).is_err());
        }
        assert_eq!(
            part_path(ROOT, "./Objects/part.model")?,
            "3D/Objects/part.model"
        );
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn cache_hit_invalidation_and_repair() -> Result<()> {
        use std::time::{Duration, UNIX_EPOCH};
        let dir = std::env::temp_dir().join(format!("ld-cache-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let path = dir.join("model.stl");
        const DATA: &[u8] = b"vertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0";
        let stamp = UNIX_EPOCH + Duration::from_secs(1700000000);
        let set = |bytes: &[u8], t| -> Result<()> {
            fs::write(&path, bytes)?;
            fs::File::options()
                .write(true)
                .open(&path)?
                .set_modified(t)?;
            Ok(())
        };
        set(DATA, stamp)?;
        let expected = load(&dir, &path, 10)?;
        let key = cache_path(&dir, &path, 10)?;
        let good = fs::read(&key)?;
        // Same metadata with an unparseable source proves the cache bypasses parsing.
        set(&[0; DATA.len()], stamp)?;
        assert_eq!(load(&dir, &path, 10)?, expected);
        assert!(load(&dir, &path, 9).is_err());
        set(&[0; 1], stamp)?;
        assert_ne!(key, cache_path(&dir, &path, 10)?);
        set(&[0; DATA.len()], stamp + Duration::from_secs(1))?;
        assert!(load(&dir, &path, 10).is_err());
        set(DATA, stamp)?;
        for i in [0, 6, 8, 12, 16, 28, good.len() - 1] {
            let mut damaged = good.clone();
            damaged[i] ^= 1;
            fs::write(&key, damaged)?;
            assert_eq!(load(&dir, &path, 10)?, expected);
            assert_eq!(fs::read(&key)?, good);
        }
        fs::write(&key, &good[..good.len() - 1])?;
        assert_eq!(load(&dir, &path, 10)?, expected);
        assert_eq!(fs::read(&key)?, good);
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
