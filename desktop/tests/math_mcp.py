"""Run against an isolated GUI demo using its ephemeral read-only MCP port."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import urllib.request


def verify(url):
    def tool(command, ok=True, **args):
        payload = dict(jsonrpc="2.0", id=1, method="tools/call",
                       params=dict(name="ld_" + command, arguments=args))
        req = urllib.request.Request(url, json.dumps(payload).encode(),
                                     {"Content-Type": "application/json"})
        with urllib.request.urlopen(req, timeout=5) as response:
            result = json.load(response)["result"]
        value = json.loads(result["content"][0]["text"])
        assert value.get("ok") is ok, (command, value)
        return value

    assert "uwTick" in tool("manage_math")["sources"]
    tool("manage_capsule", action="create", kind="math")
    tool("manage_capsule", action="fold", number=2, kind="math")
    tool("preview_math", name="gain", inputs=["uwTick"], expr="2*A")
    tool("manage_math", action="create", name="gain", inputs=["uwTick"], expr="2*A")
    tool("manage_math", action="create", name="child", inputs=["gain"], expr="A+1", capsule=2)
    tool("manage_math", False, action="update", name="gain", inputs=["child"])
    tool("manage_trigger", action="configure", source="child", kind="rise", mode="single", level=3)
    tool("bind_plots", target="wave", vars=["ai.demo_sine.ref", "child"])
    assert "child" in tool("manage_math", False, action="delete", name="gain")["dependencies"]
    tool("manage_math", action="delete", name="gain", cascade=True)
    assert tool("manage_trigger")["trigger"]["mode"] == "free"
    tool("create_algorithm", id="pid", language="cpp", inputs=["x"], outputs=["p", "total"],
         params={"Kp": 2}, code="""static double total;
void init(){total=0;}
void step(const Input& in,Output& out,double dt){
  total+=in.x; out.total=total; out.p=param.Kp*in.x;
}""")
    tool("compile_algorithm", id="pid")
    samples = [[2], [3]]
    tool("test_algorithm", id="pid", samples=samples, dt=0.001)
    assert tool("compare_algorithm", id="pid", samples=samples,
                reference=[[4, 2], [6, 5]], dt=0.001)["rmse"] == 0
    tool("bind_algorithm", id="pid", bindings=["uwTick"])
    tool("run_algorithm", id="pid")
    tool("set_algorithm_params", id="pid", params={"Kp": 3})
    assert tool("test_algorithm", id="pid", samples=samples, dt=0.001)["values"][1] == [9, 5]
    time.sleep(.15)
    assert len(tool("get_state")["math"]) == 2
    v = tool("read_snapshot", names=["pid.p", "uwTick"], fresh=False)["values"]
    assert v["pid.p"]["value"] == 3 * v["uwTick"]["value"], v
    shadow = tool("compare_shadow", input="uwTick", output="pid.p", seconds=.1)
    assert shadow["samples"] >= 16 and shadow["timing"]["calls"] > 0, shadow.get("timing")
    tool("analyze_wave", names=["pid.total"])
    tool("update_algorithm", id="pid", code="bad source")
    tool("compile_algorithm", False, id="pid")
    assert tool("run_algorithm", id="pid", action="status")["active"]
    tool("run_algorithm", id="pid", action="stop")
    assert not tool("get_state")["math"]
    rows = [dict(name="uwTick", min=0, max=100000, step=1, delta=10, hz=1000)]
    groups = tool("manage_tuning", action="create", title="PID", rows=rows)["groups"]
    assert not groups[0]["unlocked"]
    tool("apply_tuning", False, group=1, values={"uwTick": 1})
    tool("rollback_tuning", False, group=1)
    tool("manage_math", action="create", name="commandStep", inputs=["uwTick"], expr="sin(t*25)>0")
    tool("manage_math", action="create", name="responseY", inputs=["commandStep"], expr="lowpass(A,15)")
    config = dict(target="commandStep", feedback="responseY", threshold=0.5,
                  pre=0.03, post=0.08, hold=0.01, group=1)
    window = tool("manage_response", action="create", config=config)["window"]
    tool("manage_response", action="start", window=window)
    time.sleep(0.75)
    tool("manage_response", action="stop", window=window)
    history = tool("manage_experiments", window=window)["experiments"]
    assert history, tool("manage_response", window=window)
    assert sum(e["shown"] for e in history) == 1
    assert history[0]["plotHz"] > 0 and history[0]["sourceHz"] > 0
    sample = tool("analyze_response", window=window, trigger=history[0]["trigger"])
    assert sample["points"] and sample["params"]["uwTick"]["state"] == "采样"
    tool("manage_experiments", action="edit", id=sample["id"], pinned=True, offset=0.1)
    assert len(tool("compare_experiments", baseline=sample["id"])["experiments"]) >= 2
    report = tool("compare_experiments", baseline=history[0]["id"], ids=[sample["id"]])
    assert report["experiments"][0]["comparison"]["waveform"]
    v = tool("manage_versions", action="save", group=1, label="sample")["version"]
    assert v["experiment"] and v["rows"][0]["dtype"] == "u32"
    assert tool("manage_versions", action="compare", id=v["id"], baseline=v["id"])["rows"][0]["delta"] == 0
    tool("manage_versions", action="load", group=1, id=v["id"])
    tool("manage_versions", False, action="rollback", group=1, id=v["id"])
    tool("restore_version", False, group=1, id=v["id"])
    assert any(not e["detail"]["ok"] for e in tool("list_operations")["items"])
    assert not tool("blackbox")["enabled"]
    tool("blackbox", False, action="enable")
    tool("manage_experiments", action="load", id=sample["id"])
    tool("manage_experiments", action="delete", id=sample["id"])
    tool("manage_math", action="delete", name="commandStep", cascade=True)



def smoke(executable):
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "demo.livedebug"
        path.write_text(json.dumps(dict(name="demo", target=dict(device="STM32F407IG", elf=""),
             watch=[dict(name="uwTick", addr=536873364, size=4, dtype="u32", count=1,
                         manual=True, visible=True, color="#62dfce")],
             windows=[dict(kind="wave", win_id="wave-1", state=dict(vars=["uwTick"]))])))
        env = dict(os.environ, QT_QPA_PLATFORM="offscreen", LIVEDEBUG_SMOKE_AI="1",
                   XDG_CONFIG_HOME=folder, XDG_DATA_HOME=folder, XDG_CACHE_HOME=folder)
        with subprocess.Popen([executable, "--workspace", "--monitor=demo", "--smoke", str(path)],
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=env) as p:
            for line in p.stdout:
                if line.startswith("AI_SMOKE "):
                    port = json.loads(line.split(" ", 1)[1])["port"]
                    verify(f"http://127.0.0.1:{port}/mcp")
                    break
                print(line, end="")
            else:
                raise AssertionError("missing demo bridge")
            log = p.communicate(timeout=10)[0]
            assert p.returncode == 0 and "Error:" not in log and "qrc:/" not in log, log
            print("GUI MCP math, trigger, WASM and deletion passed")


if __name__ == "__main__":
    smoke(sys.argv[1])
