use serde_json::Value;

fn mode(w: &Value) -> String {
    w["fmt"]
        .as_str()
        .unwrap_or("auto")
        .trim()
        .to_ascii_lowercase()
}
pub(super) fn scale(w: &Value) -> f64 {
    if !w["dtype"]
        .as_str()
        .is_some_and(|d| d.starts_with(['i', 'u']))
    {
        return 1.;
    }
    mode(w)
        .strip_prefix('q')
        .filter(|s| s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse::<i32>().ok())
        .filter(|n| (1..=62).contains(n))
        .map_or(1., |n| 2f64.powi(-n))
}

// Match Python's seven significant digits, including exponent rollover.
fn number(v: f64) -> String {
    let scientific = format!("{v:.6e}");
    let Some((mantissa, exp)) = scientific.split_once('e') else {
        return scientific;
    };
    let e = exp.parse::<i32>().unwrap();
    if !(-4..7).contains(&e) {
        let m = mantissa.trim_end_matches('0').trim_end_matches('.');
        format!("{m}e{e:+03}")
    } else {
        let digits = (6 - e) as usize;
        let text = format!("{v:.digits$}");
        if digits == 0 {
            text
        } else {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        }
    }
}

pub(crate) fn format(w: &Value, values: &[f64]) -> String {
    let dtype = w["dtype"].as_str().unwrap_or("");
    let dtype_bits = match dtype {
        "i8" | "u8" => 8,
        "i16" | "u16" => 16,
        "f64" => 64,
        _ => 32,
    };
    let float = dtype.starts_with('f');
    let bit_size = w["bit_size"]
        .as_u64()
        .filter(|&b| !float && b > 0 && b <= dtype_bits as u64)
        .map(|b| b as usize);
    let bits = bit_size.unwrap_or(dtype_bits);
    let raw = |v: f64| match dtype {
        "f32" => (v as f32).to_bits() as u64,
        "f64" => v.to_bits(),
        _ => (v as i64 as u64) & (u64::MAX >> (64 - bits)),
    };
    let mut fmt = mode(w);
    if fmt == "auto" && w["is_ptr"] == true {
        fmt = "hex".into();
    }
    if fmt == "ascii" {
        let text: String = values
            .iter()
            .flat_map(|&v| raw(v).to_le_bytes().into_iter().take(dtype_bits / 8))
            .take_while(|b| *b != 0)
            .map(|b| {
                if (32..=126).contains(&b) {
                    b as char
                } else {
                    '.'
                }
            })
            .collect();
        return format!("\"{text}\"");
    }
    let factor = scale(w);
    let items: Vec<_> = values
        .iter()
        .map(|&v| match fmt.as_str() {
            "hex" if w["is_ptr"] == true && values.len() == 1 && v == 0. => "NULL".into(),
            "hex" => {
                let width = bits.div_ceil(4).max(2);
                format!("0x{:0width$X}", raw(v))
            }
            "bin" => {
                let digits = format!("{:0bits$b}", raw(v));
                if float || bits < 8 {
                    format!("0b{digits}")
                } else {
                    let groups: Vec<_> = (0..bits)
                        .step_by(4)
                        .map(|i| &digits[i..(i + 4).min(bits)])
                        .collect();
                    format!("0b{}", groups.join("_"))
                }
            }
            "auto" if v.fract() == 0. && w["enum_map"][(v as i64).to_string()].is_string() => {
                let key = (v as i64).to_string();
                format!("{} ({key})", w["enum_map"][&key].as_str().unwrap())
            }
            _ if float || factor != 1. => number(v * factor),
            _ => v.to_string(),
        })
        .collect();
    if items.len() == 1 {
        items.join("")
    } else {
        format!("[{}]", items.join(", "))
    }
}

#[test]
fn formats() {
    let check = |dtype: &str, fmt: &str, values: &[f64]| {
        format(&serde_json::json!({"dtype":dtype,"fmt":fmt}), values)
    };
    assert_eq!(check("i16", "Q15", &[-16384., 1.]), "[-0.5, 3.051758e-05]");
    assert_eq!(check("i16", "hex", &[-1.]), "0xFFFF");
    assert_eq!(check("f32", "hex", &[1.]), "0x3F800000");
    assert_eq!(check("u8", "bin", &[10.]), "0b0000_1010");
    assert_eq!(check("u16", "ascii", &[16961., 0., 65.]), "\"AB\"");
    assert_eq!(check("f64", "q15", &[12345678.]), "1.234568e+07");
    assert_eq!(check("u32", "dec", &[12345670.]), "12345670");
    assert_eq!(number(1e-4), "0.0001");
    assert_eq!(
        format(
            &serde_json::json!({"dtype":"i32","bit_size":4,"fmt":"hex"}),
            &[-1.]
        ),
        "0x0F"
    );
    assert_eq!(
        format(
            &serde_json::json!({"dtype":"i32","bit_size":4,"fmt":"bin"}),
            &[-1.]
        ),
        "0b1111"
    );
    assert_eq!(
        format(
            &serde_json::json!({"dtype":"i32","enum_map":{"-1":"ERR_FAIL","0":"ERR_OK"},"fmt":"auto"}),
            &[-1.]
        ),
        "ERR_FAIL (-1)"
    );
}
