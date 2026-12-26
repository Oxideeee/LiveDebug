//! Import model geometry without extracting archive members onto disk.
use crate::ffi::{MeshBatch, MeshFace};
use serde_json::{json, Value};
use std::{collections::HashMap, io::Read, path::Path};
use std::{fs, io::Write, path::PathBuf};
type Point = [f64; 3];
type Face = [Point; 3];
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_FACES: usize = 1_000_000;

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

fn slicer_colors(project: &str, model: &str) -> HashMap<String, Rgb> {
    let mut out = HashMap::new();
    let (Ok(settings), Ok(doc)) = (
        serde_json::from_str::<Value>(project),
        roxmltree::Document::parse(model),
    ) else {
        return out;
    };
    let palette = &settings["filament_colour"];
    for obj in doc.descendants().filter(|n| n.has_tag_name("object")) {
        let Some(id) = obj.attribute("id") else {
            continue;
        };
        if let Some(c) = obj
            .descendants()
            .find(|n| n.has_tag_name("metadata") && n.attribute("key") == Some("extruder"))
            .and_then(|n| n.attribute("value").unwrap_or("1").parse::<usize>().ok())
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| palette[i].as_str())
            .and_then(rgb)
        {
            out.insert(id.to_owned(), c);
        }
    }
    out
}

fn part_path(parent: &str, path: &str) -> Result<String> {
    if path.contains(['\\', ':', '%', '\0'])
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
    let full = if path.starts_with('/') || clean.starts_with("3D/") {
        clean
    } else {
        format!(
            "{}/{}",
            parent.rsplit_once('/').ok_or("invalid model path")?.0,
            clean
        )
    };
    if !full.starts_with("3D/") || !full.to_ascii_lowercase().ends_with(".model") {
        return Err("invalid model path".into());
    }
    Ok(full)
}

const ROOT: &str = "3D/3dmodel.model";
fn assemble(
    parts: &HashMap<String, String>,
    colors: &HashMap<String, Rgb>,
) -> Result<Vec<Triangle>> {
    let docs = parts
        .iter()
        .map(|(name, xml)| Ok((name.as_str(), roxmltree::Document::parse(xml)?)))
        .collect::<Result<HashMap<_, _>>>()?;
    let doc = docs.get(ROOT).ok_or("missing 3MF model")?;
    let mut objects = HashMap::new();
    let mut palettes = HashMap::new();
    for (&name, d) in &docs {
        for node in d.descendants() {
            let Some(id) = node.attribute("id") else {
                continue;
            };
            match node.tag_name().name() {
                "object" => {
                    objects.insert((name, id), node);
                }
                "basematerials" | "colorgroup" => {
                    let pal = node
                        .children()
                        .filter(|n| n.has_tag_name("base") || n.has_tag_name("color"))
                        .map(|n| {
                            n.attribute("displaycolor")
                                .or_else(|| n.attribute("color"))
                                .and_then(rgb)
                        })
                        .collect::<Vec<_>>();
                    palettes.insert((name, id), pal);
                }
                _ => {}
            }
        }
    }
    let mut pending: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("item"))
        .take(10001)
        .map(|n| (ROOT.to_owned(), n, vec![], None))
        .collect();
    if pending.is_empty() {
        pending.extend(
            doc.descendants()
                .filter(|n| n.has_tag_name("object"))
                .take(10001)
                .map(|n| (ROOT.to_owned(), n, vec![], None)),
        )
    }
    if pending.len() > 10000 {
        return Err("3MF component limit".into());
    }
    pending.reverse();
    let mut faces = vec![];
    let mut visits = 0;
    let mut vertex_budget = MAX_FACES * 4;
    while let Some((mut name, item, mut transforms, inherited)) = pending.pop() {
        visits += 1;
        if visits > 10000 || transforms.len() > 8 {
            return Err("3MF component limit".into());
        }
        let id = item
            .attribute(if item.has_tag_name("object") {
                "id"
            } else {
                "objectid"
            })
            .ok_or("missing object id")?;
        if let Some(path) = item.attributes().find(|a| a.name() == "path") {
            name = part_path(&name, path.value())?;
        } else if !objects.contains_key(&(name.as_str(), id)) {
            let mut matches = docs.keys().filter(|p| objects.contains_key(&(**p, id)));
            if let Some(&other) = matches.next() {
                if matches.next().is_some() {
                    return Err("ambiguous object id".into());
                }
                name = other.to_owned();
            }
        }
        let obj = objects
            .get(&(name.as_str(), id))
            .ok_or("unresolved 3MF object")?;
        let fallback = colors.get(id).copied().or(inherited);
        let matrix = item
            .attribute("transform")
            .unwrap_or("1 0 0 0 1 0 0 0 1 0 0 0")
            .split_whitespace()
            .map(str::parse::<f64>)
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if matrix.len() != 12 {
            return Err("invalid 3MF transform".into());
        }
        transforms.push(matrix);
        let mut vertices = Vec::new();
        let children_start = pending.len();
        for node in obj.descendants() {
            match node.tag_name().name() {
                "vertex" => {
                    let coord = |k| -> Result<f64> {
                        Ok(node.attribute(k).ok_or("missing coordinate")?.parse()?)
                    };
                    let mut p = [coord("x")?, coord("y")?, coord("z")?];
                    for m in transforms.iter().rev() {
                        p = std::array::from_fn(|i| {
                            p[0] * m[i] + p[1] * m[i + 3] + p[2] * m[i + 6] + m[i + 9]
                        });
                    }
                    vertex_budget = vertex_budget.checked_sub(1).ok_or("3MF vertex limit")?;
                    vertices.push(p);
                }
                "triangle" => {
                    if faces.len() >= MAX_FACES {
                        return Err("too many triangles".into());
                    }
                    let point = |k| -> Result<Point> {
                        let i = node
                            .attribute(k)
                            .ok_or("missing vertex index")?
                            .parse::<usize>()?;
                        Ok(*vertices.get(i).ok_or("invalid vertex index")?)
                    };
                    let color = node
                        .attribute("pid")
                        .or_else(|| obj.attribute("pid"))
                        .and_then(|pid| {
                            let index = node
                                .attribute("p1")
                                .or_else(|| obj.attribute("pindex"))?
                                .parse::<usize>()
                                .ok()?;
                            *palettes
                                .get(&(name.as_str(), pid))
                                .or_else(|| palettes.get(&(ROOT, pid)))?
                                .get(index)?
                        });
                    faces.push(Triangle(
                        [point("v1")?, point("v2")?, point("v3")?],
                        Some(color.or(fallback).unwrap_or([128, 140, 165])),
                    ));
                }
                "component" => {
                    if pending.len() >= 10000 {
                        return Err("3MF component limit".into());
                    }
                    pending.push((name.clone(), node, transforms.clone(), fallback));
                }
                _ => {}
            }
        }
        pending[children_start..].reverse();
    }
    Ok(faces)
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
    for grid in [
        64., 48., 40., 32., 24., 20., 16., 12., 10., 8., 6., 4., 2., 1.,
    ] {
        let key = |p: Point| -> [u8; 3] {
            std::array::from_fn(|i| {
                ((p[i] - lo[i]) / (hi[i] - lo[i]).max(1e-9) * grid).round() as u8
            })
        };
        let valid = |[a, b, c]: [[u8; 3]; 3]| a != b && a != c && b != c;
        if faces
            .iter()
            .filter(|f| valid(f.0.map(key)))
            .take(limit + 1)
            .count()
            > limit
        {
            continue;
        }
        let mut cells = HashMap::new();
        for p in faces.iter().flat_map(|f| &f.0) {
            let (sum, n) = cells.entry(key(*p)).or_insert(([0.; 3], 0.));
            for (x, y) in sum.iter_mut().zip(centered(*p)) {
                *x += y;
            }
            *n += 1.;
        }
        let reduced: Vec<_> = faces
            .iter()
            .map(|f| (f.0.map(key), f.1))
            .filter(|f| valid(f.0))
            .map(|(f, col)| {
                Triangle(
                    f.map(|k| {
                        let (sum, n) = cells[&k];
                        sum.map(|v| v / n)
                    }),
                    col,
                )
            })
            .collect();
        if !reduced.is_empty() {
            return Ok(reduced);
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
        "3mf" => {
            let mut zip = zip::ZipArchive::new(file)?;
            let mut parts = HashMap::new();
            let mut budget = MAX_BYTES;
            let mut project = String::new();
            let mut model = String::new();
            for i in 0..zip.len() {
                if parts.len() > 1024 {
                    return Err("too many 3MF parts".into());
                }
                let mut entry = zip.by_index(i)?;
                let name = entry.name().to_owned();
                let dest = match name.as_str() {
                    "Metadata/project_settings.config" => &mut project,
                    "Metadata/model_settings.config" => &mut model,
                    _ if name.eq_ignore_ascii_case(ROOT) => {
                        parts.entry(ROOT.to_owned()).or_default()
                    }
                    _ if name.starts_with("3D/")
                        && name.to_ascii_lowercase().ends_with(".model") =>
                    {
                        parts.entry(part_path(ROOT, &name)?).or_default()
                    }
                    _ => continue,
                };
                if !dest.is_empty() || entry.size() > budget {
                    return Err("invalid 3MF member".into());
                }
                let n = (&mut entry).take(budget + 1).read_to_string(dest)?;
                budget = budget.checked_sub(n as u64).ok_or("3MF too large")?;
            }
            assemble(&parts, &slicer_colors(&project, &model))?
        }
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
const MAGIC: &[u8; 8] = b"LDMESH\x01\0";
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
    let rows = serde_json::from_str::<Vec<Value>>(windows).unwrap_or_default();
    let base = Path::new(source).parent().unwrap_or(Path::new("."));
    let mut buffer = vec![];
    let mut meshes = json!({});
    let mut remaining = 100_000usize;
    for (i, w) in rows.iter().enumerate() {
        if w["kind"] != "pose" {
            continue;
        }
        for (j, obj) in w["state"]["pose_objects"]
            .as_array()
            .into_iter()
            .flatten()
            .take(10)
            .enumerate()
        {
            if obj["model"] != "文件" {
                continue;
            }
            let path = crate::project::resolve(base, obj["file"].as_str().unwrap_or_default());
            let limit = obj["max_tris"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .or_else(|| obj["max_tris"].as_u64().map(|v| v as usize))
                .unwrap_or(8000usize)
                .clamp(1, 50000)
                .min(remaining);
            let key = format!("{i}/{j}");
            meshes[key] = match load(dir, &path, limit) {
                Ok(faces) => {
                    remaining -= faces.len();
                    let meta = json!({"first":buffer.len(),"count":faces.len()});
                    buffer.extend(faces);
                    meta
                }
                Err(e) => json!({"error":format!("{} · {e}",path.display())}),
            };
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
