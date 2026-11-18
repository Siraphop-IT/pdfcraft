//! Where a form XObject draws: its `/Matrix` and `/BBox`, read strictly.

use pdfcraft_content::Matrix;
use pdfcraft_cos::{Dict, Document, Object};

/// A form's or an annotation appearance's `/Matrix`, the array and each entry direct or by reference: absent or null
/// is the identity, present but malformed is an error (guessing the identity would put its content in the
/// wrong place). A reference to a reference is malformed here: readers disagree on following it
/// (Poppler doesn't, the app's renderer does), so where the content draws can't be told.
pub(super) fn matrix_of(doc: &Document, dict: &Dict) -> Result<Matrix, ()> {
    let Some(m) = dict.get(b"Matrix") else { return Ok(Matrix::IDENTITY) };
    // Each reference is followed one hop. The array is read in place when written directly, and
    // its length checked before any entry is read: the walk reads it at every `Do`, and an array of
    // any length would be copied each time.
    let held;
    let m = match m {
        Object::Ref(r) => {
            held = doc.get(*r);
            &*held
        }
        direct => direct,
    };
    // A null value is no entry (ISO 32000-2 §7.3.9), whether given directly or by reference.
    if matches!(m, Object::Null) {
        return Ok(Matrix::IDENTITY);
    }
    let items = m.as_array().filter(|a| a.len() == 6).ok_or(())?;
    let mut values = [0.0; 6];
    for (value, item) in values.iter_mut().zip(items) {
        let n = match item {
            Object::Ref(r) => doc.get(*r).as_f64(),
            direct => direct.as_f64(),
        };
        *value = n.filter(|n| n.is_finite()).ok_or(())?;
    }
    Ok(Matrix(values))
}

/// A form's `/BBox` as `[x0 y0 x1 y1]`: absent is `None`, present but malformed is an error.
pub(super) fn bbox_of(doc: &Document, dict: &Dict) -> Result<Option<[f64; 4]>, ()> {
    let Some(b) = dict.get(b"BBox") else { return Ok(None) };
    // Only a reference is resolved; a direct value is read in place, since `resolve` copies it.
    // The walk reads the box at every `Do`, and a direct array of any length (or an entry that is
    // itself a large array) would be copied each time.
    let held;
    let b = match b {
        Object::Ref(_) => {
            held = doc.resolve(b);
            &*held
        }
        direct => direct,
    };
    // A null value is no entry (ISO 32000-2 §7.3.9), whether given directly or by reference.
    if matches!(b, Object::Null) {
        return Ok(None);
    }
    // The length is checked before any entry is read.
    let items = b.as_array().filter(|a| a.len() == 4).ok_or(())?;
    let mut v = [0.0; 4];
    for (value, item) in v.iter_mut().zip(items) {
        let n = match item {
            Object::Ref(_) => doc.resolve(item).as_f64(),
            direct => direct.as_f64(),
        };
        *value = n.filter(|n| n.is_finite()).ok_or(())?;
    }
    let [a, b, c, d] = v;
    Ok(Some([a.min(c), b.min(d), a.max(c), b.max(d)]))
}
