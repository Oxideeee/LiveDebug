//! Pixel-bucket envelopes for dense, already windowed waveform data.
use numpy::{IntoPyArray, PyArray1, PyArrayMethods, PyReadonlyArray1, PyUntypedArrayMethods};
use pyo3::{exceptions::PyValueError, prelude::*};

type Input<'py> = PyReadonlyArray1<'py, f64>;
type Points<'py> = Bound<'py, PyArray1<f64>>;
type Envelope<'py> = (Points<'py>, Points<'py>, Points<'py>, Points<'py>);

// A read-only NumPy borrow does not prevent Python from changing an array after
// we release the GIL. Snapshot the viewport, never the entire WatchItem.
fn snapshot(array: &Input<'_>) -> PyResult<Vec<f64>> {
    if !array.data().is_aligned() || array.strides()[0] % 8 != 0 {
        return Err(PyValueError::new_err("unaligned waveform data"));
    }
    Ok(match array.as_slice() {
        Ok(values) => values.to_vec(),
        // The four columns of an archived prefix can be strided views.
        Err(_) => array.as_array().iter().copied().collect(),
    })
}

#[pyfunction]
fn wave_envelope<'py>(
    py: Python<'py>,
    times: Input<'py>,
    lower: Input<'py>,
    upper: Input<'py>,
    last: Input<'py>,
    window: (f64, f64, usize),
    line: bool,
) -> PyResult<Envelope<'py>> {
    let width = window.2;
    let n = times.len();
    if width == 0
        || width > i64::MAX as usize
        || lower.len() != n
        || upper.len() != n
        || last.len() != n
    {
        return Err(PyValueError::new_err("invalid waveform width or lengths"));
    }
    let ts = snapshot(&times)?;
    let mn = snapshot(&lower)?;
    // Raw (non-pyramid) samples share one array for all three value channels.
    let upper = (!upper.is(&*lower)).then(|| snapshot(&upper)).transpose()?;
    let last = (!last.is(&*lower)).then(|| snapshot(&last)).transpose()?;

    let (t, y, max, end) = py.detach(|| {
        let mx = upper.as_deref().unwrap_or(&mn);
        let ls = last.as_deref().unwrap_or(&mn);
        crate::envelope::reduce(&ts, &mn, mx, ls, window, line)
    });
    let t = t.into_pyarray(py);
    let y = y.into_pyarray(py);
    if line {
        Ok((t, y.clone(), y.clone(), y))
    } else {
        Ok((t, y, max.into_pyarray(py), end.into_pyarray(py)))
    }
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(wave_envelope, m)?)
}
