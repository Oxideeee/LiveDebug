"""3MF / STL 网格读取 + 抽稀 + 归一化（无第三方依赖）。

3MF 是 ZIP + XML：``3D/3dmodel.model`` 里是 <vertices>/<triangles>；
Bambu/Prusa 等切片软件会把网格拆到 ``3D/Objects/object_*.model``，
主模型只用 <components p:path="..."> 引用，这里递归解析并套用变换。
"""
from __future__ import annotations

import io
import struct
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

import numpy as np

CORE = "{http://schemas.microsoft.com/3dmanufacturing/core/2015/02}"
PROD = "{http://schemas.microsoft.com/3dmanufacturing/production/2015/06}"


def _matrix(txt: str | None) -> np.ndarray:
    """3MF 的 12 个数：4x3 行主序，返回 4x4。"""
    m = np.eye(4, dtype=np.float64)
    if not txt:
        return m
    v = [float(x) for x in txt.split()]
    if len(v) != 12:
        return m
    # 3MF: 前 9 个数是 3x3 旋转（行主序），后 3 个是平移
    m[:3, :3] = np.array(v[:9], dtype=np.float64).reshape(3, 3)
    m[:3, 3] = np.array(v[9:12], dtype=np.float64)
    return m


def _mesh_of(obj: ET.Element):
    vs, ts = [], []
    mesh = obj.find(CORE + "mesh")
    if mesh is None:
        return None
    for v in mesh.iter(CORE + "vertex"):
        vs.append((float(v.get("x", 0)), float(v.get("y", 0)), float(v.get("z", 0))))
    for t in mesh.iter(CORE + "triangle"):
        ts.append((int(t.get("v1", 0)), int(t.get("v2", 0)), int(t.get("v3", 0))))
    if not vs or not ts:
        return None
    return np.asarray(vs, dtype=np.float64), np.asarray(ts, dtype=np.int64)


def _hex_rgb(txt: str | None):
    if not txt:
        return None
    t = txt.strip().lstrip("#")
    if len(t) < 6:
        return None
    try:
        return (int(t[0:2], 16), int(t[2:4], 16), int(t[4:6], 16))
    except ValueError:
        return None


def _slicer_colors(zf: zipfile.ZipFile) -> dict:
    """Bambu/Orca：project_settings.config 的 filament_colour + model_settings 的 extruder。"""
    import json
    out: dict = {}
    try:
        txt = zf.read("Metadata/project_settings.config").decode("utf-8", "ignore")
        filament = json.loads(txt).get("filament_colour") or []
        pal = [_hex_rgb(c) for c in filament]
    except Exception:  # noqa: BLE001
        return out
    if not pal:
        return out
    try:
        root = ET.fromstring(zf.read("Metadata/model_settings.config"))
        for obj in root.iter("object"):
            oid = obj.get("id")
            if not oid:
                continue
            for md in obj.iter("metadata"):
                if md.get("key") == "extruder":
                    try:
                        idx = int(md.get("value", "1")) - 1
                    except ValueError:
                        continue
                    if 0 <= idx < len(pal) and pal[idx]:
                        out[oid] = pal[idx]
                    break
    except Exception:  # noqa: BLE001
        pass
    return out


def _load_model(zf: zipfile.ZipFile, name: str, obj_colors: dict | None = None):
    root = ET.fromstring(zf.read(name))
    objects = {}
    for o in root.iter(CORE + "object"):
        oid = o.get("id")
        if oid is not None:
            objects[oid] = o
    verts, tris, cols = [], [], []
    base = 0
    mats: dict = {}
    for bm in root.iter(CORE + "basematerials"):
        mid = bm.get("id", "")
        mats[mid] = [_hex_rgb(b.get("displaycolor")) for b in bm.iter(CORE + "base")]

    def add_mesh(obj: ET.Element, mat: np.ndarray, depth: int = 0,
                 fb: tuple | None = None):
        nonlocal base
        if depth > 8:
            return
        mesh = _mesh_of(obj)
        if mesh is not None:
            v, t = mesh
            h = np.hstack([v, np.ones((len(v), 1))])
            v2 = (mat @ h.T).T[:, :3]
            # 颜色：object 级 pid/pindex，triangle 级 pid/p1 覆盖
            opid = obj.get("pid")
            oidx = obj.get("pindex")
            tri_cols = []
            for tr in obj.iter(CORE + "triangle"):
                pid = tr.get("pid", opid)
                p1 = tr.get("p1", oidx)
                col = None
                if pid in mats and p1 is not None:
                    try:
                        pal = mats[pid]
                        col = pal[int(p1)] if 0 <= int(p1) < len(pal) else None
                    except (ValueError, TypeError):
                        col = None
                tri_cols.append(col if col is not None else (fb or (128, 140, 165)))
            verts.append(v2)
            tris.append(t + base)
            cols.extend(tri_cols)
            base += len(v)
            return
        for comp in obj.iter(CORE + "component"):
            cid = comp.get("objectid")
            if cid is None:
                continue
            cpath = comp.get(PROD + "path")
            sub_name = name
            sub_objects = objects
            if cpath:
                sub_name = cpath.lstrip("/")
                try:
                    sub_root = ET.fromstring(zf.read(sub_name))
                except KeyError:
                    continue
                sub_objects = {x.get("id"): x for x in sub_root.iter(CORE + "object")}
            target = sub_objects.get(cid)
            if target is None and not cpath:
                # 有些导出不带 p:path：到其它 .model 里找这个 object id
                for other in zf.namelist():
                    if other.lower().endswith(".model") and other != sub_name:
                        try:
                            r = ET.fromstring(zf.read(other))
                        except Exception:  # noqa: BLE001
                            continue
                        cand = {x.get("id"): x for x in r.iter(CORE + "object")}
                        if cid in cand:
                            target = cand[cid]
                            break
            if target is not None:
                cf = (obj_colors or {}).get(cid) or (obj_colors or {}).get(obj.get("id", ""))
                add_mesh(target, mat @ _matrix(comp.get("transform")), depth + 1, cf)

    # build item 优先；没有 build 就把所有 object 都画
    items = list(root.iter(CORE + "item"))
    if items:
        for it in items:
            oid = it.get("objectid")
            if oid in objects:
                add_mesh(objects[oid], _matrix(it.get("transform")),
                         fb=(obj_colors or {}).get(oid))
    else:
        for o in objects.values():
            add_mesh(o, np.eye(4), fb=(obj_colors or {}).get(o.get("id", "")))
    if not verts:
        return None
    colors = np.asarray(cols, dtype=np.uint8) if len(cols) == len(np.vstack(tris)) else None
    return np.vstack(verts), np.vstack(tris), colors


def load_3mf(path: str | Path):
    """返回 (verts Nx3, tris Mx3, color|None)。"""
    path = Path(path)
    with zipfile.ZipFile(path) as zf:
        names = zf.namelist()
        model = next((n for n in names if n.lower().endswith(".model")), None)
        if model is None:
            raise ValueError("3MF 里没有 .model 文件")
        out = _load_model(zf, model, _slicer_colors(zf))
    if out is None:
        raise ValueError("3MF 里没有可用的网格")
    return out


def load_stl(path: str | Path):
    """二进制/ASCII STL -> (verts, tris, None)。"""
    data = Path(path).read_bytes()
    if data[:5].lower() == b"solid" and b"facet" in data[:2000].lower():
        verts, tris = [], []
        cur = []
        for line in data.decode("ascii", "ignore").splitlines():
            s = line.strip().split()
            if len(s) == 4 and s[0] == "vertex":
                cur.append(tuple(float(x) for x in s[1:]))
                if len(cur) == 3:
                    i = len(verts)
                    verts.extend(cur)
                    tris.append((i, i + 1, i + 2))
                    cur = []
        if not verts:
            raise ValueError("空 STL")
        return np.asarray(verts, dtype=np.float64), np.asarray(tris, dtype=np.int64), None
    n = struct.unpack_from("<I", data, 80)[0]
    rec = np.frombuffer(data, dtype=np.uint8, count=n * 50, offset=84).reshape(n, 50)
    f = rec[:, 12:48].copy().view("<f4").reshape(n, 3, 3).astype(np.float64)
    v = f.reshape(-1, 3)
    t = np.arange(len(v), dtype=np.int64).reshape(-1, 3)
    return v, t, None


def decimate(verts: np.ndarray, tris: np.ndarray, max_tris: int = 4000,
             colors: np.ndarray | None = None):
    """顶点聚类抽稀：按包围盒网格合并顶点，删退化三角形。"""
    if len(tris) <= max_tris:
        return (verts, tris) if colors is None else (verts, tris, colors)
    lo, hi = verts.min(0), verts.max(0)
    span = np.maximum(hi - lo, 1e-9)
    for g in (64, 48, 40, 32, 24, 20, 16, 12, 10, 8, 6):
        q = np.round((verts - lo) / span * g).astype(np.int32)
        uniq, inv = np.unique(q, axis=0, return_inverse=True)
        centro = np.zeros((len(uniq), 3))
        np.add.at(centro, inv, verts)
        cnt = np.bincount(inv, minlength=len(uniq)).reshape(-1, 1)
        centro /= np.maximum(cnt, 1)
        t2 = inv[tris]
        ok = ((t2[:, 0] != t2[:, 1]) & (t2[:, 1] != t2[:, 2]) & (t2[:, 0] != t2[:, 2]))
        t2 = t2[ok]
        if len(t2) <= max_tris * 1.3:
            if colors is not None:
                return centro, t2.astype(np.int64), colors[np.arange(len(tris))[ok]]
            return centro, t2.astype(np.int64)
    if colors is not None:
        return centro, t2.astype(np.int64), colors[np.arange(len(tris))[ok]]
    return centro, t2.astype(np.int64)


def normalize(verts: np.ndarray) -> np.ndarray:
    """居中 + 最长边缩放到 1.0。"""
    lo, hi = verts.min(0), verts.max(0)
    c = (lo + hi) / 2.0
    s = float(np.max(hi - lo))
    if s <= 1e-9:
        s = 1.0
    return (verts - c) / s


def load_mesh(path: str | Path, max_tris: int = 8000):
    """按扩展名载入，返回 (verts, tris, colors)（已抽稀、归一化）。"""
    p = Path(path)
    ext = p.suffix.lower()
    if ext == ".3mf":
        v, t, c = load_3mf(p)
    elif ext == ".stl":
        v, t, c = load_stl(p)
    else:
        raise ValueError(f"不支持的格式: {ext}")
    v = normalize(v)
    if c is not None and len(c) == len(t):
        v, t, c = decimate(v, t, max_tris, c)
    else:
        v, t = decimate(v, t, max_tris)
        c = None
    return v, t, c
