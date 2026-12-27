//! Restricted, synchronous compiler and interpreter. Call compile on a worker.
use serde_json::Value;
use wasmi::{
    Config, EnforcedLimits, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder,
    TypedFunc,
};

const MAX_BINARY: usize = 128 * 1024;
const MEMORY: usize = 1024 * 1024;
const FUEL: u64 = 200_000;

fn names(spec: &Value, key: &str) -> Result<Vec<String>, String> {
    let list = spec[key]
        .as_array()
        .ok_or_else(|| format!("缺少 {key} 数组"))?;
    if list.len() > 64 || (key == "outputs" && list.is_empty()) {
        return Err(format!("{key} 数量无效，上限 64"));
    }
    let mut result = Vec::new();
    for item in list {
        let name = identifier(item.as_str().unwrap_or_default())?;
        if result.contains(&name) {
            return Err(format!("重复字段 {name}"));
        }
        result.push(name);
    }
    Ok(result)
}

fn identifier(name: &str) -> Result<String, String> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .enumerate()
            .all(|(i, c)| c.is_ascii_alphabetic() || c == b'_' || (i > 0 && c.is_ascii_digit()))
    {
        return Err("字段名必须是长度不超过 64 的 ASCII 标识符".into());
    }
    Ok(name.to_owned())
}

fn record(name: &str, fields: &[String]) -> String {
    let members = if fields.is_empty() {
        "ld_unused".into()
    } else {
        fields.join(",")
    };
    format!("typedef struct {{ double {members}; }} {name};\n")
}

fn parameters(spec: &Value) -> Result<(Vec<String>, Vec<u8>), String> {
    let mut keys = Vec::new();
    let mut bytes = Vec::new();
    if let Some(params) = spec.get("params") {
        let map = params
            .as_object()
            .filter(|m| m.len() <= 64)
            .ok_or("params 必须是至多 64 项的对象")?;
        keys = map
            .keys()
            .map(|key| identifier(key))
            .collect::<Result<Vec<_>, _>>()?;
        keys.sort();
        for key in &keys {
            let x = map[key]
                .as_f64()
                .filter(|x| x.is_finite())
                .ok_or("参数必须是有限数值")?;
            bytes.extend(x.to_le_bytes());
        }
    }
    Ok((keys, bytes))
}

fn source(spec: &Value, cpp: bool) -> Result<String, String> {
    let code = spec["code"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 65536 && !s.contains('\0'))
        .ok_or("源码为空、含 NUL 或超过 64 KiB")?;
    let mut src = record("Input", &names(spec, "inputs")?);
    src += &record("Output", &names(spec, "outputs")?);
    let (keys, _) = parameters(spec)?;
    src += &record("Parameters", &keys);
    let args = if cpp {
        "ld_in, ld_out"
    } else {
        "&ld_in, &ld_out"
    };
    let linkage = if cpp { "extern \"C\"" } else { "" };
    Ok(format!(
        r#"{src}
static Parameters param;
static Input ld_in;
static Output ld_out;
static double t;
#line 1 "algorithm"
{code}

#line 1 "wrapper"
{linkage} void ld_init(void) {{ init(); }}
{linkage} Parameters *ld_params(void) {{ return &param; }}
{linkage} Input *ld_input(void) {{ return &ld_in; }}
{linkage} Output *ld_output(void) {{ return &ld_out; }}
{linkage} void ld_step(double now, double delta) {{
    t = now;
    Output zero = {{0}};
    ld_out = zero;
    step({args}, delta);
}}
"#
    ))
}

pub fn compile(spec: &Value) -> Result<String, String> {
    let cpp = match spec["language"].as_str() {
        Some("cpp") => true,
        Some("c") => false,
        _ => return Err("仅支持 c 或 cpp".into()),
    };
    let bytes = sandbox(&source(spec, cpp)?, cpp)?;
    let module = validate(&bytes)?;
    instantiate(&module, &parameters(spec)?.1)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(not(target_os = "linux"))]
fn sandbox(_: &str, _: bool) -> Result<Vec<u8>, String> {
    Err("本平台缺少受支持的隔离编译环境，需要 Linux、bubblewrap、clang 和 wasm-ld".into())
}

#[cfg(target_os = "linux")]
fn sandbox(src: &str, cpp: bool) -> Result<Vec<u8>, String> {
    use std::{
        collections::BTreeSet,
        env,
        io::{Read, Write},
        path::PathBuf,
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };
    let local = env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/opt/ld-wasm/bin"));
    let find = |name: &str| {
        local
            .iter()
            .cloned()
            .chain(env::split_paths(&env::var_os("PATH").unwrap_or_default()))
            .map(|p| p.join(name))
            .find(|p| p.is_absolute() && p.is_file())
            .ok_or_else(|| format!("未找到 {name}，请检查 ~/.local/opt/ld-wasm/bin 或 PATH"))
    };
    let compiler = if cpp { "clang++" } else { "clang" };
    let mut cmd = Command::new("/usr/bin/prlimit");
    cmd.env_clear().current_dir("/").args([
        "--cpu=5",
        "--as=1073741824",
        "--fsize=4194304",
        "--core=0",
        "--nofile=128",
        "--",
        "/usr/bin/bwrap",
        "--die-with-parent",
        "--unshare-all",
        "--new-session",
        "--tmpfs",
        "/tmp",
        "--chdir",
        "/tmp",
        "--setenv",
        "PATH",
        "/bin",
        "--setenv",
        "LD_LIBRARY_PATH",
        "/deps",
    ]);
    // Only trusted toolchain executables and their shared objects enter the
    // private mount namespace. No host /proc, home, headers or working tree.
    let mut libs = BTreeSet::new();
    for tool in [compiler, "wasm-ld"] {
        let path = find(tool)?;
        let deps = Command::new("/usr/bin/ldd")
            .env_clear()
            .env("PATH", "/usr/bin")
            .env("LD_LIBRARY_PATH", path.parent().unwrap().join("../lib"))
            .arg(&path)
            .output()
            .map_err(|e| format!("无法检查 {tool} 动态库: {e}"))?;
        let list = String::from_utf8_lossy(&deps.stdout);
        if list.contains("not found") {
            return Err(format!("{tool} 缺少动态库: {list}"));
        }
        for line in list.lines() {
            if let Some(p) = line.split_whitespace().find(|s| s.starts_with('/')) {
                let file = PathBuf::from(p);
                let dest = if line.contains("=>") {
                    PathBuf::from("/deps").join(file.file_name().ok_or("无效动态库路径")?)
                } else {
                    file.clone()
                };
                if libs.insert(dest.clone()) {
                    cmd.arg("--ro-bind").arg(file).arg(dest);
                }
            }
        }
        cmd.arg("--ro-bind")
            .arg(path.canonicalize().map_err(err)?)
            .arg(format!("/bin/{tool}"));
    }
    cmd.arg(format!("/bin/{compiler}")).args([
        "--target=wasm32",
        "-nostdlib",
        "-nostdinc",
        "-mbulk-memory",
        "-fno-builtin",
        "-fno-exceptions",
        "-fno-rtti",
        "-fno-color-diagnostics",
        "-ferror-limit=5",
        "-O1",
        "-fuse-ld=/bin/wasm-ld",
        "-Wl,--no-entry,--threads=1,--strip-all,--export=ld_init,--export=ld_step,--export=ld_params,--export=ld_input,--export=ld_output",
        "-x",
        if cpp {"c++"}else{"c"},
        "-",
        "-o",
        "-",
    ]);
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("无法启动隔离编译，请安装 prlimit 和 bubblewrap: {e}"))?;
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let read = |stream: &mut dyn Read, n: usize| {
        let mut buf = Vec::new();
        stream.take(n as u64).read_to_end(&mut buf).map_err(err)?;
        Ok::<_, String>(buf)
    };
    thread::scope(|s| {
        let writer = s.spawn(move || stdin.write_all(src.as_bytes()));
        let out = s.spawn(move || read(&mut { stdout }, MAX_BINARY + 1));
        let log = s.spawn(move || read(&mut { stderr }, 8192));
        let start = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if start.elapsed() < Duration::from_secs(8) => {
                    thread::sleep(Duration::from_millis(10))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("隔离编译超时或进程异常".into());
                }
            }
        };
        let diagnostics = log.join().unwrap()?;
        let bytes = out.join().unwrap()?;
        if bytes.len() > MAX_BINARY {
            return Err("WASM 超过 128 KiB".into());
        }
        if !status.success() {
            return Err(format!(
                "隔离编译失败 ({status})，请检查 bubblewrap、clang、wasm-ld 和源码: {}",
                String::from_utf8_lossy(&diagnostics)
            ));
        }
        writer.join().unwrap().map_err(err)?;
        Ok(bytes)
    })
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn validate(bytes: &[u8]) -> Result<Module, String> {
    let mut config = Config::default();
    config
        .consume_fuel(true)
        .enforced_limits(EnforcedLimits::strict());
    let module = Module::new(&Engine::new(&config), bytes).map_err(err)?;
    if module.imports().next().is_some() {
        return Err("禁止 WASM 导入".into());
    }
    Ok(module)
}

struct State {
    store: Store<StoreLimits>,
    memory: Memory,
    input: usize,
    output: usize,
    run: TypedFunc<(f64, f64), ()>,
}

fn instantiate(module: &Module, params: &[u8]) -> Result<State, String> {
    let limits = StoreLimitsBuilder::new()
        .memory_size(MEMORY)
        .table_elements(1024)
        .tables(1)
        .memories(1)
        .instances(1)
        .build();
    let mut store = Store::new(module.engine(), limits);
    store.limiter(|s| s);
    store.set_fuel(FUEL).map_err(err)?;
    let instance = Linker::new(module.engine())
        .instantiate_and_start(&mut store, module)
        .map_err(err)?;
    let memory = instance.get_memory(&store, "memory").ok_or("缺少 memory")?;
    let run = instance.get_typed_func(&store, "ld_step").map_err(err)?;
    let mut pointer = |name| {
        instance
            .get_typed_func::<(), i32>(&store, name)
            .map_err(err)?
            .call(&mut store, ())
            .map(|v| v as u32 as usize)
            .map_err(err)
    };
    let input = pointer("ld_input")?;
    let output = pointer("ld_output")?;
    let param = pointer("ld_params")?;
    memory.write(&mut store, param, params).map_err(err)?;
    instance
        .get_typed_func::<(), ()>(&store, "ld_init")
        .map_err(err)?
        .call(&mut store, ())
        .map_err(err)?;
    Ok(State {
        store,
        memory,
        input,
        output,
        run,
    })
}

pub struct Machine {
    module: Module,
    params: Vec<u8>,
    state: State,
    inputs: usize,
    outputs: usize,
}

impl Machine {
    pub fn new(spec: &Value) -> Result<Self, String> {
        let inputs = names(spec, "inputs")?.len();
        let outputs = names(spec, "outputs")?.len();
        let hex = spec["wasm"]
            .as_str()
            .filter(|s| s.len() <= MAX_BINARY * 2 && s.len() % 2 == 0 && s.is_ascii())
            .ok_or("无效 WASM 或超过 128 KiB")?;
        let bytes = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(err))
            .collect::<Result<Vec<_>, _>>()?;
        let module = validate(&bytes)?;
        let params = parameters(spec)?.1;
        let state = instantiate(&module, &params)?;
        Ok(Self {
            module,
            params,
            state,
            inputs,
            outputs,
        })
    }
    pub fn reset(&mut self) -> Result<(), String> {
        self.state = instantiate(&self.module, &self.params)?;
        Ok(())
    }
    pub fn step(&mut self, t: f64, dt: f64, inputs: &[f64]) -> Result<Vec<f64>, String> {
        if inputs.len() != self.inputs
            || !t.is_finite()
            || !dt.is_finite()
            || !inputs.iter().all(|v| v.is_finite())
        {
            return Err("输入数量不符或含非有限值".into());
        }
        let s = &mut self.state;
        let bytes: Vec<_> = inputs.iter().flat_map(|v| v.to_le_bytes()).collect();
        s.memory.write(&mut s.store, s.input, &bytes).map_err(err)?;
        s.store.set_fuel(FUEL).map_err(err)?;
        s.run.call(&mut s.store, (t, dt)).map_err(err)?;
        let mut data = vec![0; 8 * self.outputs];
        s.memory.read(&s.store, s.output, &mut data).map_err(err)?;
        data.as_chunks::<8>()
            .0
            .iter()
            .map(|chunk| {
                let n = f64::from_le_bytes(*chunk);
                if n.is_finite() {
                    Ok(n)
                } else {
                    Err("算法输出非有限值".into())
                }
            })
            .collect()
    }
}

#[cfg(target_os = "linux")]
mod python;

pub(crate) enum Processor {
    Wasm(Box<Machine>),
    #[cfg(target_os = "linux")]
    Python(python::Python),
}
impl Processor {
    pub fn validate_python(spec: &Value) -> Result<(), String> {
        names(spec, "inputs")?;
        names(spec, "outputs")?;
        parameters(spec)?;
        if !spec["params"].is_object()
            || !spec["code"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty() && s.len() <= 65536 && !s.contains('\0'))
        {
            return Err("Python 源码为空或超过 64 KiB，或参数无效".into());
        }
        Ok(())
    }
    pub fn new(spec: &Value) -> Result<Self, String> {
        if spec["language"] == "python" {
            Self::validate_python(spec)?;
            #[cfg(target_os = "linux")]
            return python::Python::new(spec).map(Self::Python);
            #[cfg(not(target_os = "linux"))]
            return Err("Python 隔离执行需要 Linux、Bubblewrap 和系统 Python 3".into());
        }
        Machine::new(spec).map(Box::new).map(Self::Wasm)
    }
    pub fn step(
        &mut self,
        t: f64,
        dt: f64,
        inputs: &[f64],
        reset: bool,
    ) -> Result<Vec<f64>, String> {
        match self {
            Self::Wasm(m) => {
                if reset {
                    m.reset()?
                }
                m.step(t, dt, inputs)
            }
            #[cfg(target_os = "linux")]
            Self::Python(p) => {
                if reset {
                    p.reset()
                }
                p.step(t, dt, inputs)
            }
        }
    }
}

// Called through QtConcurrent. Neither the compiler nor test execution uses
// the project's live instance or any probe handles.
pub(crate) fn editor_trial(request: &str) -> String {
    fn trial(request: &str) -> Result<Value, String> {
        let input: Value = serde_json::from_str(request).map_err(err)?;
        let mut spec = input["spec"].clone();
        let sample = input["sample"]
            .as_array()
            .ok_or("需要测试输入")?
            .iter()
            .map(|v| v.as_f64().ok_or("测试输入必须为数值"))
            .collect::<Result<Vec<_>, _>>()?;
        if sample.len() != names(&spec, "inputs")?.len() {
            return Err("请为每个输入填写一个测试值".into());
        }
        if spec["language"] != "python" {
            spec["wasm"] = Value::String(compile(&spec)?);
        }
        let mut machine = Processor::new(&spec)?;
        machine.step(0., 0., &sample, false)?;
        let dt = input["dt"]
            .as_f64()
            .filter(|dt| *dt > 0.)
            .ok_or("测试步长应大于零")?;
        let values = machine.step(dt, dt, &sample, false)?;
        Ok(serde_json::json!({"spec":spec,"values":values}))
    }
    trial(request)
        .unwrap_or_else(|e| serde_json::json!({"error":e}))
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn invalid_editor_sample_does_not_compile() {
        let req = json!({"spec":spec(),"sample":[1.]});
        assert!(editor_trial(&req.to_string()).contains("测试值"));
    }
    #[test]
    #[ignore = "requires system CPython and bubblewrap"]
    fn python_editor() {
        let mut spec = json!({"language":"python","inputs":["A"],"outputs":["value"],"params":{"k":2},
            "code":"import math\ndef step(x,t,dt):\n    state['sum']=state.get('sum',0)+math.sqrt(x.A)\n    return param.k*state['sum']"});
        let request = json!({"spec":spec,"sample":[9],"dt":0.001});
        let result: Value = serde_json::from_str(&editor_trial(&request.to_string())).unwrap();
        assert_eq!(result["values"][0], 12., "{result}");
        let mut p = Processor::new(&spec).unwrap();
        for (reset, want) in [(false, 6.), (false, 12.), (true, 6.)] {
            assert_eq!(p.step(0., 0., &[9.], reset).unwrap(), [want]);
        }
        spec["code"] = json!("def step(:");
        assert!(Processor::new(&spec).err().unwrap().contains("第 1 行"));
        spec["code"] = json!("open('/etc/passwd')");
        assert!(Processor::new(&spec)
            .err()
            .unwrap()
            .contains("FileNotFoundError"));
        spec["code"] = json!("def step(x,t,dt):\n    while True: pass");
        let mut p = Processor::new(&spec).unwrap();
        assert!(p.step(0., 0., &[1.], false).unwrap_err().contains("超时"));
    }
    fn spec() -> Value {
        json!({"language":"cpp","inputs":["target","actual"],"outputs":["P","I"],"params":{"Kp":2},"code":"static double x; void init(){x=1;} void step(const Input& in,Output& out,double dt){out.P=param.Kp*in.target; x+=dt*in.actual; out.I=x+t;}"})
    }
    #[test]
    fn rejects_invalid_specs() {
        let mut v = spec();
        v["inputs"] = json!(["x;", "x"]);
        assert!(source(&v, true).is_err());
        v["inputs"] = json!(["x", "x"]);
        assert!(source(&v, true).is_err());
        v["inputs"] = json!([]);
        for hex in [
            "a",
            "😃",
            "zz",
            "0061736d01000000010401600000020701016101620000",
            "0061736d010000000503010011",
        ] {
            v["wasm"] = json!(hex);
            assert!(Machine::new(&v).is_err());
        }
    }
    #[test]
    fn enforces_guest_limits_before_calling_init() {
        // (module (func (loop br 0)) (start 0))
        let looping = validate(b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\x02\x01\0\x08\x01\0\x0a\x09\x01\x07\0\x03\x40\x0c\0\x0b\x0b").unwrap();
        let error = instantiate(&looping, &[]).err().unwrap();
        assert!(error.contains("fuel"), "{error}");
        // (module (memory 17)) exceeds the 16-page limit.
        let large = validate(b"\0asm\x01\0\0\0\x05\x03\x01\0\x11").unwrap();
        let error = instantiate(&large, &[]).err().unwrap();
        assert_ne!(error, "缺少 memory");
        let import = validate(b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x02\x07\x01\x01a\x01b\0\0");
        assert_eq!(import.err().unwrap(), "禁止 WASM 导入");
    }

    #[test]
    #[ignore = "requires Linux bubblewrap and LLVM"]
    fn toolchain() {
        let mut v = spec();
        v["wasm"] = json!(compile(&v).unwrap());
        let mut m = Machine::new(&v).unwrap();
        assert!(m.step(0., 0., &[]).is_err());
        for expected in [5., 7.] {
            assert_eq!(m.step(2., 0.5, &[3., 4.]).unwrap(), [6., expected]);
        }
        m.reset().unwrap();
        assert_eq!(m.step(2., 0.5, &[3., 4.]).unwrap(), [6., 5.]);
        v["params"]["Kp"] = json!(4);
        assert_eq!(
            Machine::new(&v).unwrap().step(2., 0.5, &[3., 4.]).unwrap(),
            [12., 5.]
        );
        v["language"] = json!("c");
        v["code"]=json!("void init(void){} void step(const Input *in, Output *out,double dt){out->P=in->actual; if(dt>0)for(;;){} }");
        v["wasm"] = json!(compile(&v).unwrap());
        let mut m = Machine::new(&v).unwrap();
        assert_eq!(m.step(0., 0., &[1., 2.]).unwrap(), [2., 0.]);
        assert!(m.step(0., 1., &[1., 2.]).unwrap_err().contains("fuel"));
        v["code"] = json!("#include \"/etc/passwd\"\nvoid init(void){}");
        assert!(compile(&v).unwrap_err().contains("file not found"));
    }
}
