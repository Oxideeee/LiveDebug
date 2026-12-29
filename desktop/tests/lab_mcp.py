"""Offline desktop MCP regression with a known delay and generated-code parity."""
import json
import math
import os
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import urllib.request


def parity(folder, files):
    vectors = json.loads(files["design.json"])
    for name in ("filter.h", "filter.hpp", "filter.py", "filter.c"):
        (folder / name).write_text(files[name])
    inputs = ", ".join(map(str, vectors["input"]))
    for lang, compiler, header, init, step in [
        ("c99", "cc", "filter.h", "Filter f; Filter_Init(&f);", "Filter_Update(&f,x[i])"),
        ("c++17", "c++", "filter.hpp", "Cascade f;", "f.update(x[i])"),
    ]:
        source = f'''#include "{header}"
#include <stdio.h>
int main(void){{ {init} double x[]={{ {inputs} }};
for(unsigned i=0;i<sizeof(x)/sizeof(*x);++i) printf("%.17g\\n",{step});
return 0;}}'''
        path = folder / ("main.c" if lang == "c99" else "main.cpp")
        path.write_text(source)
        subprocess.run([compiler, "-std="+lang, path, "-o", folder/"run"], check=True)
        values = list(map(float, subprocess.check_output([folder/"run"]).splitlines()))
        assert len(values) == len(vectors["input"])
        assert max(abs(a-b) for a, b in zip(values, vectors["expected"])) < 1e-9
    out = subprocess.check_output([sys.executable, "-c",
        f"from filter import update;print(*map(update,[{inputs}]))"], cwd=folder)
    assert max(abs(a-b) for a,b in zip(map(float,out.split()),vectors["expected"])) < 1e-9


def smoke(executable):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        path = root / "demo.livedebug"
        csv = root / "data.csv"
        rng = random.Random(43)
        x = [rng.random()-0.5+math.sin(2*math.pi*125*i/2000) for i in range(12000)]
        csv.write_text("Index,Time,x,y,fixed\n"+"".join(
            f"{i},{i/2000},{v},{x[max(0,i-8)]},16384\n" for i,v in enumerate(x)))
        path.write_text(json.dumps(dict(name="demo",target=dict(device="STM32F407IG",elf=""),
            watch=[dict(name=n,addr=536873364+4*i,size=4,dtype="f32",count=1,manual=True,
                        visible=True,color="#62dfce") for i,n in enumerate(["x","y"])] + [
                dict(name="fixed",addr=536873372,size=2,dtype="i16",count=1,manual=True,
                     visible=True,color="#62dfce",fmt="q15")],
            windows=[dict(kind="wave",win_id="wave-1",state=dict(vars=["x","y"]))])))
        env = dict(os.environ,QT_QPA_PLATFORM="offscreen",LIVEDEBUG_SMOKE_AI="1",
                   XDG_CONFIG_HOME=folder,XDG_CACHE_HOME=folder,XDG_DATA_HOME=folder)
        with subprocess.Popen([executable,"--workspace","--replay="+str(csv),"--smoke",str(path)],
                              stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,env=env) as p:
            for line in p.stdout:
                if line.startswith("AI_SMOKE "):
                    port=json.loads(line.split(" ",1)[1])["port"]
                    break
                print(line,end="")
            else:
                raise AssertionError("missing bridge")

            def tool(name, /, **args):
                body=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="ld_"+name,arguments=args))
                req=urllib.request.Request(f"http://127.0.0.1:{port}/mcp",json.dumps(body).encode(),
                                           {"Content-Type":"application/json"})
                with urllib.request.urlopen(req,timeout=4) as r:
                    reply=json.load(r)
                obj=json.loads(reply["result"]["content"][0]["text"])
                assert obj["ok"],(name,obj)
                return obj

            try:
                fixed = tool("analyze_wave", names=["fixed"], points=2)["channels"][0]
                assert fixed["mean"] == fixed["latest"] == 0.5, fixed
                assert all(point[1] == 0.5 for point in fixed["samples"])
                data=[[[i/100, i, 2*i+1] for i in range(40)]]
                model=tool("fit_model",inputs=["x"],outputs=["y"],model="linear",
                           datasets=[dict(rows=data[0])])["models"][0]
                assert model["validation"]["rmse"]<1e-6,model
                tool("manage_identification",action="create",inputs=["x"],outputs=["y"],model="linear")
                tool("manage_identification",action="preview")
                import time
                for _ in range(30):
                    if tool("manage_identification",action="get")["ready"]:
                        break
                    time.sleep(.03)
                tool("manage_identification",action="publish",name="identified")
                dyn=tool("fit_model",inputs=["x"],outputs=["y"],model="arx",order=1,delay=8)
                assert dyn["models"][0]["validation"]["rmse"]<1e-5,dyn["models"][0]["validation"]
                for kind in ["frequency","delay","waterfall"]:
                    tool("manage_window",action="spawn",kind=kind)
                pair=dict(input="x",output="y",nfft=1024,display=True)
                assert tool("frequency_response",**pair)["metrics"]["validBins"] > 100
                fit=tool("identify_system",model="first_delay",**pair)["fit"]
                assert abs(fit["delay"]-0.004)<0.0002,fit
                tool("find_resonance",**pair)
                assert abs(tool("analyze_delay",**pair)["metrics"]["delayMs"]-4)<0.05
                assert abs(tool("analyze_spectrogram",input="x",nfft=1024,display=True)["peaks"][0][1]-125)<1
                stages=[dict(type=t,fc=125,q=5,n=4) for t in ("notch","butter","mean","median","ema")]
                tool("manage_filter",action="create",input="x",stages=stages)
                tool("preview_filter")
                tool("compare_filter")
                files=tool("export_filter")["files"]
                assert "cmsis.h" not in files
                assert "cmsis.h" in tool("export_filter",stages=stages[:2])["files"]
                tool("manage_filter",action="preview")
                import time
                for _ in range(12):
                    if tool("manage_filter",action="get")["ready"]:
                        break
                    time.sleep(.05)
                tool("manage_filter",action="publish",name="filtered")
            finally:
                log=p.communicate(timeout=10)[0]
                print(log[:800])
            assert p.returncode==0 and "qrc:/" not in log and "Error:" not in log,log
        parity(root,files)
        print("11 tools, 4 ms delay, 125 Hz ridge and C99/C++17/Python parity passed")


if __name__=="__main__":
    smoke(sys.argv[1])
