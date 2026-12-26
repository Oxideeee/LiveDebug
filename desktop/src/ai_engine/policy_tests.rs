use super::*;
use std::{fs, io::Write, path::PathBuf};

fn check(result: Value, expected: &[f64]) {
    assert_eq!(result["ok"], true, "{result}");
    let ys = result["output"].as_array().unwrap();
    assert_eq!(ys.len(), expected.len());
    for (v, e) in ys.iter().zip(expected) {
        assert!((v.as_f64().unwrap() - e).abs() < 1e-6, "{v} vs {e}")
    }
}
#[test]
fn python_math_and_short_circuit() {
    let a = json!({"mode":"expr","inputs":["VQF_INS.Yaw","a"],"state":[3,4],"t":0.25,"params":{"exprs":[
        "-2**2","2**3**2","2**-2","-7//3","7//-3","-7%3","7%-3","1.0//.1",
        "0 < x0 < 5","0 < x0 < 2","t+x[0]+x[-1]+VQF_INS_Yaw+1e-2",
        "1/0 if False else 42 if not False and True else 0","True or 1/0","False and x[9]","1>2>1/0",
        "sin(pi/2)+cos(0)+atan2(1,0)","clamp(20,-3,5)+clip(-4,-2,7)+sign(-1)",
        "max(1,2,3)-min(1,2,3)+sqrt(4)+log(exp(1))+log10(10)+log(e)",
        "asin(0)+acos(1)+atan(0)+sinh(0)+cosh(0)+tanh(0)+tan(0)",
        "floor(1.9)+ceil(.1)+abs(-4)+sign(0)","not 2==3","2+3*4"
    ]}});
    check(
        eval_shadow(&a),
        &[
            -4.,
            512.,
            0.25,
            -3.,
            -3.,
            2.,
            -2.,
            9.,
            1.,
            0.,
            10.26,
            42.,
            1.,
            0.,
            0.,
            2. + std::f64::consts::FRAC_PI_2,
            2.,
            7.,
            1.,
            6.,
            1.,
            14.,
        ],
    );
}
#[test]
fn rejects_unsafe_or_undefined_expressions() {
    for e in [
        "__import__('os')",
        "evil(2) if False else 1",
        "a.b",
        "sin(x=1)",
        "x[-2]",
        "1/0",
        "1%0",
        "1//0",
        "sqrt(-1)",
        "exp(999)",
        "1e999",
        "nan",
        "inf",
        "1 +",
        "2**",
        "[0]",
        "x.__class__",
        &"-".repeat(100),
        &"1".repeat(4097),
        &"1+".repeat(500),
    ] {
        let r = eval_shadow(&json!({"mode":"expr","expr":e,"state":[2]}));
        assert_eq!(r["ok"], false, "{e}: {r}");
    }
}
#[test]
fn expr_injection_clamps_repeats_last_and_counts() {
    let a = json!({"kind":"expr","inputs":["a"],"outputs":[{"max":1},{"min":-1},{}],"exprs":["a+t","-x0"]});
    let mut b = InternalInjectorBinding::new(Binding::parse(&a, false).unwrap(), &a, 2.).unwrap();
    let y = b.evaluate(3., &[3.]).unwrap();
    assert_eq!(y.iter().map(|v| v.1).collect::<Vec<_>>(), [1., -1., -3.]);
    assert_eq!(b.info()["saturation_count"], 2);
    assert!(b.evaluate(3.001, &[2.]).unwrap().is_empty());
}

pub(crate) struct Model(pub PathBuf);
impl Drop for Model {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
impl Model {
    fn new(ext: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!("ld-p4-{}-{id}.{ext}", std::process::id())))
    }
    fn eval(&self, x: &[f64]) -> Value {
        eval_shadow(&json!({"mode":"mlp","state":x,"params":{"model_path":self.0}}))
    }
    fn zip(entries: &[(&str, Vec<u8>)]) -> Self {
        let file = Self::new("npz");
        let mut z = zip::ZipWriter::new(fs::File::create_new(&file.0).unwrap());
        for (name, bytes) in entries {
            z.start_file(
                format!("{name}.npy"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            z.write_all(bytes).unwrap();
        }
        z.finish().unwrap();
        file
    }
}
fn npy(ver: u8, dtype: &str, shape: &str, fortran: bool, data: &[u8]) -> Vec<u8> {
    let order = if fortran { "True" } else { "False" };
    let mut h = format!("{{'descr': '{dtype}', 'fortran_order': {order}, 'shape': ({shape}), }}");
    let prefix = if ver == 1 { 10 } else { 12 };
    h.push_str(&" ".repeat(63 - (prefix + h.len()) % 64));
    h.push('\n');
    let mut out = b"\x93NUMPY".to_vec();
    out.extend([ver, 0]);
    out.extend(&(h.len() as u32).to_le_bytes()[..prefix - 8]);
    out.extend(h.as_bytes());
    out.extend(data);
    out
}
pub(crate) fn http_model() -> Model {
    Model::zip(&[("W0", npy(1, "<f8", "1, 1", false, &2f64.to_le_bytes()))])
}
#[test]
fn numpy_fortran_and_activations_match_python() {
    // Reference values from live_debug.ai_engine.InternalInjectorBinding.evaluate.
    let w0 = [1f32, -2., 2., 1., 3., 1.]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    let w1 = [1f64, 2., 3., 4.]
        .into_iter()
        .flat_map(f64::to_be_bytes)
        .collect::<Vec<_>>();
    let act = "tanh"
        .chars()
        .flat_map(|c| (c as u32).to_le_bytes())
        .collect::<Vec<_>>();
    let b = [1i32, -2]
        .into_iter()
        .flat_map(i32::to_le_bytes)
        .collect::<Vec<_>>();
    let f = Model::zip(&[
        ("W0", npy(1, "<f4", "2, 3", true, &w0)),
        ("act0", npy(1, "<U4", "", false, &act)),
        ("W1", npy(2, ">f8", "2, 2", false, &w1)),
        ("b1", npy(2, "<i4", "2,", false, &b)),
        ("act1", npy(3, "|S4", "", false, b"gelu")),
    ]);
    for x in [vec![1., 2., -1.], vec![1., 2., -1., 999.]] {
        check(f.eval(&x), &[0.29549929674986436, -0.033395827410750596]);
    }
    check(
        f.eval(&[1.]),
        &[-0.07222719227734507, -0.00046362951148484776],
    );
    let f = Model::zip(&[
        ("W0", npy(1, "|i1", "1, 1", false, &[255])),
        ("W1", npy(1, "<u2", "1, 1", false, &[2, 0])),
    ]);
    check(f.eval(&[1.]), &[-2. * 1f64.tanh()]);
}
#[test]
fn json_models_and_invalid_files() {
    let f = Model::new("json");
    assert_eq!(f.eval(&[])["ok"], false);
    for s in [
        r#"[{"W":[[1,2]]}]"#,
        r#"{"layers":[{"w":[[1,2]],"act":"identity"}]}"#,
    ] {
        fs::write(&f.0, s).unwrap();
        check(f.eval(&[3., 4.]), &[11.]);
        check(f.eval(&[3.]), &[3.]);
        check(f.eval(&[3., 4., 5.]), &[11.]);
    }
    for s in [
        "broken",
        r#"[{"W":[[1],[2,3]]}]"#,
        r#"[{"W":[[1]],"b":[1,2]}]"#,
    ] {
        fs::write(&f.0, s).unwrap();
        assert_eq!(f.eval(&[])["ok"], false)
    }
    for w in [
        vec![1],
        npy(1, "|O", "1, 1", false, &[0]),
        npy(1, "<f8", "1, 1", false, &f64::NAN.to_le_bytes()),
        npy(1, "|i1", "1,", false, &[1]),
        npy(1, "|u1", "1, 2", false, &[1]),
    ] {
        assert_eq!(Model::zip(&[("W0", w)]).eval(&[])["ok"], false);
    }
    let f = Model::zip(&[
        ("W0", npy(1, "|u1", "1, 1", false, &[1])),
        ("b0", npy(1, "|u1", "2,", false, &[1, 2])),
    ]);
    assert_eq!(f.eval(&[])["ok"], false);
    let f = Model::new("npz");
    fs::write(&f.0, b"bad zip").unwrap();
    assert_eq!(f.eval(&[])["ok"], false);
}

#[test]
fn activation_aliases_and_sigmoid_bounds() {
    for act in ["", "linear", "none", " Identity ", "relu"] {
        check(
            eval_shadow(&json!({"mode":"mlp","layers":[{"W":[[2]],"act":act}],"state":[1]})),
            &[2.],
        );
    }
    let r =
        eval_shadow(&json!({"mode":"mlp","layers":[{"W":[[1]],"act":"sigmoid"}],"state":[-999]}));
    assert_eq!(r["output"][0].as_f64(), Some(1. / (1. + 60f64.exp())));
    let f = Model::new("json");
    fs::File::create_new(&f.0)
        .unwrap()
        .set_len(64 * 1024 * 1024 + 1)
        .unwrap();
    assert!(f.eval(&[])["error"].as_str().unwrap().contains("64 MiB"));
}
