//! Import model geometry without extracting archive members onto disk.
use serde_json::{json, Value};
use std::{collections::HashMap, io::Read, path::Path};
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

fn model(xml: &str) -> Result<Vec<Face>> {
    let doc = roxmltree::Document::parse(xml)?;
    let objects: HashMap<_, _> = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "object")
        .filter_map(|n| Some((n.attribute("id")?, n)))
        .collect();
    let mut faces = vec![];
    let mut pending: Vec<_> = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "item")
        .map(|n| (n, vec![]))
        .collect();
    let mut visits = 0;
    while let Some((item, mut transforms)) = pending.pop() {
        visits += 1;
        if visits > 10000 || transforms.len() > 8 {
            return Err("3MF component limit".into());
        }
        let obj = objects
            .get(item.attribute("objectid").ok_or("missing object id")?)
            .ok_or("unresolved 3MF object")?;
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
                    faces.push([point("v1")?, point("v2")?, point("v3")?]);
                }
                "component" => {
                    if pending.len() > 10000 || node.attributes().any(|a| a.name() == "path") {
                        return Err("unsupported 3MF component".into());
                    }
                    pending.push((node, transforms.clone()));
                }
                _ => {}
            }
        }
    }
    Ok(faces)
}

fn normalize(faces: Vec<Face>, limit: usize) -> Result<Vec<Face>> {
    if faces.is_empty() || limit == 0 {
        return Err("empty mesh".into());
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in faces.iter().flatten() {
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
        return Ok(faces.into_iter().map(|f| f.map(centered)).collect());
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
            .filter(|f| valid(f.map(key)))
            .take(limit + 1)
            .count()
            > limit
        {
            continue;
        }
        let mut cells = HashMap::new();
        for p in faces.iter().flatten() {
            let (sum, n) = cells.entry(key(*p)).or_insert(([0.; 3], 0.));
            for (x, y) in sum.iter_mut().zip(centered(*p)) {
                *x += y;
            }
            *n += 1.;
        }
        let reduced: Vec<_> = faces
            .iter()
            .map(|f| f.map(key))
            .filter(|f| valid(*f))
            .map(|f| {
                f.map(|k| {
                    let (sum, n) = cells[&k];
                    sum.map(|v| v / n)
                })
            })
            .collect();
        if !reduced.is_empty() {
            return Ok(reduced);
        }
    }
    Err("cannot simplify mesh within triangle budget".into())
}

fn load(path: &Path, limit: usize) -> Result<Vec<Face>> {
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
            stl(&data)?
        }
        "3mf" => {
            let mut zip = zip::ZipArchive::new(file)?;
            let name = zip
                .file_names()
                .find(|s| s.eq_ignore_ascii_case("3D/3dmodel.model"))
                .ok_or("missing 3MF model")?
                .to_owned();
            let mut xml = String::new();
            zip.by_name(&name)?
                .take(MAX_BYTES + 1)
                .read_to_string(&mut xml)?;
            if xml.len() as u64 > MAX_BYTES {
                return Err("3MF model too large".into());
            }
            model(&xml)?
        }
        _ => return Err("expected STL or 3MF".into()),
    };
    normalize(faces, limit)
}

pub fn load_meshes(source: &str, windows: &str) -> String {
    let Ok(rows) = serde_json::from_str::<Vec<Value>>(windows) else {
        return "{}".to_owned();
    };
    let mut input = json!({"profile":{"windows":rows}});
    attach(
        &mut input,
        Path::new(source).parent().unwrap_or(Path::new(".")),
    );
    input["meshes"].to_string()
}

pub fn attach(input: &mut Value, base: &Path) {
    let mut meshes = json!({});
    let mut remaining = 100_000usize;
    for (i, w) in input["profile"]["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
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
                .unwrap_or(8000usize)
                .clamp(1, 50000)
                .min(remaining);
            let key = format!("{i}/{j}");
            meshes[key] = match load(&path, limit) {
                Ok(faces) => {
                    remaining -= faces.len();
                    json!({"faces":faces})
                }
                Err(e) => json!({"error":format!("{} · {e}",path.display())}),
            };
        }
    }
    input["meshes"] = meshes;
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
        let result = load_meshes(
            dir.join("test.livedebug").to_str().unwrap(),
            &windows.to_string(),
        );
        std::fs::remove_dir_all(dir).unwrap();
        let meshes: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(meshes.as_object().unwrap().len(), 2);
        assert_eq!(meshes["1/1"]["faces"].as_array().unwrap().len(), 1);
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
        assert_eq!(normalize(faces, 1).unwrap()[0][2], [-0.5, 0.25, 0.]);
        assert!(stl(&bytes[..130]).is_err());
        assert!(normalize(vec![[[f64::NAN; 3]; 3]], 1).is_err());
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
                faces.extend([[a, b, c], [a, c, d]]);
            }
        }
        let reduced = normalize(faces, 100).unwrap();
        assert!(reduced.len() <= 100);
        let area: f64 = reduced
            .iter()
            .map(|[a, b, c]| ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.)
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
        let faces = model(xml).unwrap();
        assert_eq!(faces[0][1], [0., 4., 0.]);
        assert!(model(&xml.replace("v3=\"2\"", "v3=\"8\"")).is_err());
        assert!(
            model(&xml.replace("component objectid=\"1\"", "component objectid=\"2\"")).is_err()
        );
    }
}
