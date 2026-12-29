"""Exercise the real desktop scene with independent 4x4 matrices, without USB."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def replay(executable, root, count, shape):
    project = root / "pose.livedebug"
    csv = root / "pose.csv"
    names = [f"FixedJoint[{i}].m" for i in range(count)]
    watches = [dict(name=n, addr=0x20000000+i*64, size=64, dtype="f32",
                    count=16, manual=True, visible=True) for i, n in enumerate(names)]
    objects = [dict(mode="4×4 齐次矩阵 HTM (16 个 f32)", m4=n, model=shape,
                    fill="实心", size="0.20", trail="0") for n in names]
    project.write_text(json.dumps(dict(
        name="pose", target=dict(device="STM32F407IG", elf=""), watch=watches,
        windows=[dict(kind="pose", win_id="pose-1", snap_zone="full", active=True,
                      state=dict(pose_objects=objects, az=0, el=0))])))
    columns = [f"{n}[{j}]" for n in names for j in range(16)]
    values = []
    for i in range(count):
        values.extend([1, 0, 0, (i % 6-2.5)*0.4, 0, 1, 0, 0,
                       0, 0, 1, (i//6-2)*0.3, 0, 0, 0, 1])
    csv.write_text("Index,Time," + ",".join(columns) + "\n" + "".join(
        f"{i},{i/100}," + ",".join(map(str, values)) + "\n" for i in range(10)))
    env = dict(os.environ, HOME=str(root), XDG_DATA_HOME=str(root), XDG_CACHE_HOME=str(root),
               XDG_CONFIG_HOME=str(root), LIVEDEBUG_SMOKE_POSE_COUNT=str(count))
    env.setdefault("QT_QPA_PLATFORM", "offscreen")
    proc = subprocess.run([executable, "--workspace", "--replay="+str(csv), "--smoke", str(project)],
                          env=env, capture_output=True, text=True, timeout=30)
    log = proc.stdout + proc.stderr
    assert proc.returncode == 0 and f"Rendered pose objects: {count}" in log, log
    print(shape, count, "OK", flush=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        for n in [1, 4, 5, 10, 11, 29, 30]:
            replay(sys.argv[1], Path(temp), n, "正方体")
        replay(sys.argv[1], Path(temp), 30, "球")
