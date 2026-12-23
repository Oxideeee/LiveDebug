//! Row-major rotation followed by translation. See PoseView._solve_obj.
pub fn transform(mode: &str, v: &[f64]) -> Vec<f64> {
    if !v.iter().all(|x| x.is_finite()) {
        return vec![];
    }
    let mut out = match (mode, v) {
        ("q1" | "q4", [w, x, y, z]) => {
            let n = w.hypot(*x).hypot(*y).hypot(*z);
            if n <= 1e-6 || !n.is_finite() {
                return vec![];
            }
            let (w, x, y, z) = (w / n, x / n, y / n, z / n);
            vec![
                1. - 2. * (y * y + z * z),
                2. * (x * y - z * w),
                2. * (x * z + y * w),
                2. * (x * y + z * w),
                1. - 2. * (x * x + z * z),
                2. * (y * z - x * w),
                2. * (x * z - y * w),
                2. * (y * z + x * w),
                1. - 2. * (x * x + y * y),
            ]
        }
        ("e1" | "e3", [roll, yaw, pitch]) => {
            let (sr, cr) = roll.to_radians().sin_cos();
            let (sy, cy) = yaw.to_radians().sin_cos();
            let (sp, cp) = pitch.to_radians().sin_cos();
            vec![
                cy * cp,
                cy * sp * sr - sy * cr,
                cy * sp * cr + sy * sr,
                sy * cp,
                sy * sp * sr + cy * cr,
                sy * sp * cr - cy * sr,
                -sp,
                cp * sr,
                cp * cr,
            ]
        }
        ("r9", m) if m.len() == 9 => m.to_vec(),
        ("m4", m) if m.len() == 16 => {
            return [0, 1, 2, 4, 5, 6, 8, 9, 10, 3, 7, 11]
                .map(|i| m[i])
                .to_vec()
        }
        _ => return vec![],
    };
    out.extend([0.; 3]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_widget_reference() {
        for (modes, v, expected) in [
            (
                ["e1", "e3"],
                vec![23., 51., -12.],
                [
                    0.6155682305982589,
                    -0.766491088417711,
                    0.1832134407033545,
                    0.7601634576191028,
                    0.5161590252208025,
                    -0.39462815204149065,
                    0.20791169081775934,
                    0.3821927158637955,
                    0.9003896138683279,
                ],
            ),
            (
                ["q1", "q4"],
                vec![2., 3., -1., 4.],
                [
                    -0.13333333333333308,
                    -0.7333333333333332,
                    0.6666666666666666,
                    0.33333333333333326,
                    -0.6666666666666663,
                    -0.6666666666666665,
                    0.9333333333333332,
                    0.13333333333333336,
                    0.3333333333333335,
                ],
            ),
        ] {
            for mode in modes {
                let m = transform(mode, &v);
                assert_eq!(m.len(), 12);
                for i in 0..9 {
                    assert!((m[i] - expected[i]).abs() < 1e-12);
                }
            }
        }
    }
    #[test]
    fn translation_and_invalid_samples() {
        let v: Vec<_> = (0..16).map(f64::from).collect();
        assert_eq!(
            transform("m4", &v),
            [0., 1., 2., 4., 5., 6., 8., 9., 10., 3., 7., 11.]
        );
        assert_eq!(transform("r9", &v[..9])[..9], v[..9]);
        assert!(transform("q4", &[0.; 4]).is_empty());
        assert!(transform("e1", &[f64::NAN; 3]).is_empty());
        assert!(transform("m4", &v[..15]).is_empty());
    }
}
