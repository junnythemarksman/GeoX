//! Bounded ISO WKB reader. Never reserve storage from an unchecked count.
use super::{guard_with_marker, spatial::Session, Column, Function, Output};
use geox::spatial::{Polygon, PolygonGeometry, MAX_VERTICES};
use libduckdb_sys as ffi;

const BOOL: ffi::duckdb_type = ffi::DUCKDB_TYPE_DUCKDB_TYPE_BOOLEAN;
pub(crate) const POLYGON: Function = Function {
    name: "geox_wkb_polygon",
    parameters: &[ffi::DUCKDB_TYPE_DUCKDB_TYPE_BLOB, BOOL, BOOL],
    returns: ffi::DUCKDB_TYPE_DUCKDB_TYPE_VARCHAR,
    callback: polygon_chunk,
};

struct Reader<'a> {
    bytes: &'a [u8],
    little: bool,
    remaining: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], &'static str> {
        let (head, tail) = self.bytes.split_first_chunk::<N>().ok_or("truncated WKB")?;
        self.bytes = tail;
        Ok(*head)
    }

    fn number(&mut self) -> Result<usize, &'static str> {
        let bytes = self.take()?;
        Ok((if self.little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        }) as usize)
    }

    fn axis(&mut self) -> Result<f64, &'static str> {
        let bytes = self.take()?;
        Ok(if self.little {
            f64::from_le_bytes(bytes)
        } else {
            f64::from_be_bytes(bytes)
        })
    }

    fn header(&mut self, tag: usize) -> Result<usize, &'static str> {
        self.little = match self.take()? {
            [0] => false,
            [1] => true,
            _ => return Err("invalid endian flag"),
        };
        if self.number()? != tag {
            return Err("wrong geometry type or dimensions");
        }
        let n = self.number()?;
        if !(1..=self.remaining / 4).contains(&n) {
            return Err("invalid WKB component count");
        }
        Ok(n)
    }

    fn part(&mut self) -> Result<Polygon, &'static str> {
        let mut part = Vec::new();
        for _ in 0..self.header(3)? {
            let count = self.number()?;
            if !(4..=self.remaining).contains(&count) {
                return Err("invalid WKB ring size");
            }
            self.remaining -= count;
            let mut ring = Vec::with_capacity(count);
            for _ in 0..count {
                ring.push([self.axis()?, self.axis()?]);
            }
            part.push(ring);
        }
        Ok(part)
    }
}

fn parse(bytes: &[u8], multi: bool, geographic: bool) -> Result<PolygonGeometry, &'static str> {
    let mut reader = Reader {
        bytes,
        little: false,
        remaining: MAX_VERTICES,
    };
    let value = if multi {
        let mut parts = Vec::new();
        for _ in 0..reader.header(6)? {
            parts.push(reader.part()?);
        }
        PolygonGeometry::MultiPolygon(parts)
    } else {
        PolygonGeometry::Polygon(reader.part()?)
    };
    if !reader.bytes.is_empty() {
        return Err("trailing WKB");
    }
    value.check(geographic)?;
    Ok(value)
}

/// # Safety
/// The string and the owning input chunk must stay live and unmodified.
unsafe fn bytes(blob: &mut ffi::duckdb_string_t) -> &[u8] {
    // SAFETY: the non-null string's inline storage or external buffer is
    // borrowed only for the duration of the callback.
    unsafe {
        let len = ffi::duckdb_string_t_length(*blob);
        std::slice::from_raw_parts(ffi::duckdb_string_t_data(blob).cast(), len as usize)
    }
}

/// # Safety
/// The non-null VARCHAR must belong to the current live chunk.
pub(super) unsafe fn decode(blob: &mut ffi::duckdb_string_t) -> Result<Vec<Polygon>, String> {
    // SAFETY: the current chunk remains live throughout deserialization.
    serde_json::from_slice::<PolygonGeometry>(unsafe { bytes(blob) })
        .map(PolygonGeometry::into_parts)
        .map_err(|_| "invalid staged polygon".into())
}

unsafe extern "C" fn polygon_chunk(
    info: ffi::duckdb_function_info,
    input: ffi::duckdb_data_chunk,
    output: ffi::duckdb_vector,
) {
    guard_with_marker(info, crate::fault::WKB_POLYGON_MARK, || {
        // SAFETY: POLYGON specifies the vector types. register_polygon
        // attaches the session to this single-threaded function.
        let (session, wkb, multi, geographic, mut out) = unsafe {
            (
                &*ffi::duckdb_scalar_function_get_extra_info(info).cast::<Session>(),
                Column::<ffi::duckdb_string_t>::new(input, 0),
                Column::<bool>::new(input, 1),
                Column::<bool>::new(input, 2),
                Output::<ffi::duckdb_string_t>::new(input, output),
            )
        };
        for row in 0..out.rows {
            let Some(mut blob) = wkb.get(row) else {
                out.set(row, None);
                continue;
            };
            // SAFETY: the blob and chunk remain live for this row.
            let wkb = unsafe { bytes(&mut blob) };
            let mut polygon = parse(
                wkb,
                multi.get(row).ok_or("missing kind")?,
                geographic.get(row).ok_or("missing CRS")?,
            )?;
            match &mut polygon {
                PolygonGeometry::Polygon(p) => session.orient(wkb, std::slice::from_mut(p))?,
                PolygonGeometry::MultiPolygon(parts) => session.orient(wkb, parts)?,
            }
            let text = serde_json::to_vec(&polygon).map_err(|e| e.to_string())?;
            // SAFETY: DuckDB copies the UTF-8 into this live output row.
            unsafe {
                ffi::duckdb_vector_assign_string_element_len(
                    out.vector,
                    row as u64,
                    text.as_ptr().cast(),
                    text.len() as u64,
                );
            }
        }
        Ok(())
    })
}
