//! `param.sfo` values, as PS5Upload's `ps5upload-pkg` reads them (`sfo_params`).

use serde::Serialize;

/// More entries than any real `param.sfo` has: a damaged count is refused, not believed.
pub const MAX_SFO_ENTRIES: usize = 256;

/// A PARAM.SFO value: text (fmt 0x0204 / 0x0004) or a 32-bit integer (fmt 0x0404).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
pub enum SfoValue {
    Text(String),
    Int(u32),
}

/// Every PARAM.SFO key in file order, integers decoded as integers.
pub fn sfo_params(buf: &[u8]) -> Result<Vec<(String, SfoValue)>, &'static str> {
    if buf.len() < 0x14 {
        return Err("SFO too small");
    }
    if &buf[..4] != b"\0PSF" {
        return Err("SFO magic mismatch");
    }
    let keys_off = u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]) as usize;
    let data_off = u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]) as usize;
    let n = u32::from_le_bytes([buf[16], buf[17], buf[18], buf[19]]) as usize;
    if keys_off > buf.len() || data_off > buf.len() || n > MAX_SFO_ENTRIES {
        return Err("SFO offsets / count out of range");
    }
    if 0x14 + n * 0x10 > buf.len() {
        return Err("SFO entry table truncated");
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let e = &buf[0x14 + i * 0x10..0x14 + (i + 1) * 0x10];
        let fmt = u16::from_le_bytes([e[2], e[3]]);
        let len = u32::from_le_bytes([e[4], e[5], e[6], e[7]]) as usize;
        // Checked sums keep a wrapped value from slipping under the `buf.len()` guards on 32-bit
        // builds.
        let Some(key_abs) = keys_off.checked_add(u16::from_le_bytes([e[0], e[1]]) as usize) else {
            continue;
        };
        let Some(d_abs) =
            data_off.checked_add(u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize)
        else {
            continue;
        };
        let Some(d_end) = d_abs.checked_add(len) else {
            continue;
        };
        if key_abs >= buf.len() || d_end > buf.len() {
            continue;
        }
        let key_end = buf[key_abs..]
            .iter()
            .position(|&b| b == 0)
            .map_or(buf.len(), |p| key_abs + p);
        let key = String::from_utf8_lossy(&buf[key_abs..key_end]).to_string();
        let data = &buf[d_abs..d_end];
        let value = if fmt == 0x0404 && len >= 4 {
            SfoValue::Int(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))
        } else {
            let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
            SfoValue::Text(String::from_utf8_lossy(&data[..end]).to_string())
        };
        out.push((key, value));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_or_foreign_bytes_are_refused() {
        assert!(sfo_params(b"").is_err());
        assert!(sfo_params(&[0u8; 0x20]).is_err());
    }
}
