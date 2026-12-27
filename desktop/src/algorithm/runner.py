"""Private line protocol for the isolated F(x) Python interpreter."""
import json
import math
import resource
import sys
import traceback
from types import SimpleNamespace

resource.setrlimit(resource.RLIMIT_NPROC, (0, 0))
resource.setrlimit(resource.RLIMIT_NOFILE, (16, 16))
source, sink = sys.stdin, sys.stdout
sys.stdout = sys.stderr


def reply(value):
    sink.write(json.dumps(value, allow_nan=False) + "\n")
    sink.flush()


def prepare():
    namespace = dict(math=math, state={}, param=SimpleNamespace(**spec["params"]))
    exec(program, namespace)
    if not callable(namespace.get("step")):
        raise ValueError("需要定义 step(x, t, dt)")
    return namespace["step"]


try:
    spec = json.loads(source.readline())
    program = compile(spec["code"], "F(x)", "exec")
    run = prepare()
    reply([])
    for line in source:
        t, dt, inputs, reset = json.loads(line)
        if reset:
            run = prepare()
        x = SimpleNamespace(**dict(zip(spec["inputs"], inputs)))
        value = run(x, t, dt)
        if not isinstance(value, (tuple, list)):
            value = [value]
        if len(value) != len(spec["outputs"]):
            raise ValueError("返回值数量与输出声明不一致")
        result = [float(v) for v in value]
        if not all(map(math.isfinite, result)):
            raise ValueError("输出必须是有限数值")
        reply(result)
except BaseException as exc:
    line = getattr(exc, "lineno", None)
    for frame in traceback.extract_tb(exc.__traceback__):
        if frame.filename == "F(x)":
            line = frame.lineno
    where = f"第 {line} 行 · " if line else ""
    reply((where + type(exc).__name__ + ": " + str(exc))[:350])
