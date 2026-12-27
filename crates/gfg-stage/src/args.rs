//! A tool's arguments, read out of its JSON.

use serde_json::Value;

use crate::Said;

/// `N` numbers in a list, or `None` if there is no such argument.
pub fn numbers<const N: usize>(v: &Value, name: &str) -> Said<Option<[f32; N]>> {
    let Some(list) = v.get(name).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let read = list.as_array().filter(|l| l.len() == N).and_then(|l| {
        let mut out = [0.0; N];
        for (to, from) in out.iter_mut().zip(l) {
            *to = from.as_f64().filter(|n| n.is_finite())? as f32;
        }
        Some(out)
    });
    read.map(Some)
        .ok_or_else(|| format!("`{name}` is a list of {N} numbers"))
}

/// A whole number, 0 or more.
pub fn whole(v: &Value, name: &str) -> Option<usize> {
    v.get(name).and_then(Value::as_u64).map(|n| n as usize)
}

/// Words, or none.
pub fn text(v: &Value, name: &str) -> String {
    let words = v.get(name).and_then(Value::as_str);
    words.unwrap_or_default().to_string()
}

/// `size`, a picture's width and height, within what a GPU will paint.
pub fn size(v: &Value) -> Said<[u32; 2]> {
    let [w, h] = numbers::<2>(v, "size")?.unwrap_or([1280.0, 720.0]);
    Ok([w, h].map(|n| (n as u32).clamp(64, 4096)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn arguments_are_read_or_refused_by_name() {
        let v = json!({"at": [1, 2.5], "size": [10, 99999], "n": 4, "bad": [1], "none": null});
        assert_eq!(numbers::<2>(&v, "at"), Ok(Some([1.0, 2.5])));
        assert_eq!(numbers::<2>(&v, "none"), Ok(None));
        assert!(numbers::<2>(&v, "bad").unwrap_err().contains("`bad`"));
        assert_eq!(size(&v), Ok([64, 4096]));
        assert_eq!((whole(&v, "n"), whole(&v, "at")), (Some(4), None));
        assert_eq!(text(&v, "gone"), "");
    }
}
