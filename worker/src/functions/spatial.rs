//! Optional GEOS C API. One context lives with the scalar function in the
//! worker's single-threaded, single-job DuckDB. GEOS receives only checked
//! two-dimensional OGC WKB. No plugin or extension discovery takes place.

use std::ffi::{c_char, c_void, CStr, CString};

use geox::job::{Capability, Failure, JoinQuery};
use geox::spatial::{validate, Predicate, Zone, GEOS_C, GEOS_VERSION};
use libduckdb_sys as ffi;

use super::{guard_with_marker, Column, Function, Output, DOUBLE};
use crate::fault::{Fault, Outcome};

pub const MATCHES: Function = Function {
    name: "geox_matches",
    parameters: &[DOUBLE, DOUBLE, ffi::DUCKDB_TYPE_DUCKDB_TYPE_INTEGER],
    returns: ffi::DUCKDB_TYPE_DUCKDB_TYPE_BOOLEAN,
    callback: matches_chunk,
};

fn unavailable() -> Fault {
    Fault::new(
        Failure::Unavailable(Capability::Geos),
        "GEOS capability check failed",
    )
}

type Handle = *mut c_void;
type Test = unsafe extern "C" fn(Handle, Handle, Handle) -> c_char;
struct Library(Handle);
impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: owned successful dlopen, after all calls and context cleanup.
        unsafe {
            libc::dlclose(self.0);
        }
    }
}

pub struct Session {
    _library: Library,
    context: Handle,
    finish: unsafe extern "C" fn(Handle),
    destroy: unsafe extern "C" fn(Handle, Handle),
    read: unsafe extern "C" fn(Handle, *const u8, usize) -> Handle,
    valid: unsafe extern "C" fn(Handle, Handle) -> c_char,
    sequence: unsafe extern "C" fn(Handle, *const f64, u32, i32, i32) -> Handle,
    ccw: unsafe extern "C" fn(Handle, Handle, *mut c_char) -> i32,
    free_sequence: unsafe extern "C" fn(Handle, Handle),
    point: unsafe extern "C" fn(Handle, f64, f64) -> Handle,
    contains: Test,
    covers: Test,
    predicate: Predicate,
    areas: Vec<Handle>,
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: all geometries and the context were created by this library.
        unsafe {
            for area in &self.areas {
                (self.destroy)(self.context, *area);
            }
            (self.finish)(self.context);
        }
    }
}

impl Session {
    fn open(predicate: Predicate) -> Outcome<Self> {
        let path = CString::new(GEOS_C).expect("constant path");
        // SAFETY: NUL-terminated absolute path to the trusted runtime.
        let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if handle.is_null() {
            return Err(unavailable());
        }
        let library = Library(handle);
        macro_rules! symbol {
            ($name:expr, $ty:ty) => {{
                // SAFETY: each symbol and signature below matches geos_c.h
                // (CAPI 1.18.1). Function pointers cannot outlive library.
                unsafe {
                    let ptr = libc::dlsym(handle, $name.as_ptr());
                    if ptr.is_null() {
                        return Err(unavailable());
                    }
                    std::mem::transmute::<Handle, $ty>(ptr)
                }
            }};
        }
        let version = symbol!(c"GEOSversion", unsafe extern "C" fn() -> *const c_char);
        // SAFETY: GEOSversion returns a static, NUL-terminated string.
        if unsafe { CStr::from_ptr(version()) }.to_bytes() != GEOS_VERSION.as_bytes() {
            return Err(unavailable());
        }
        let init = symbol!(c"GEOS_init_r", unsafe extern "C" fn() -> Handle);
        // Resolve all symbols before allocating a context.
        let finish = symbol!(c"GEOS_finish_r", unsafe extern "C" fn(Handle));
        let destroy = symbol!(c"GEOSGeom_destroy_r", unsafe extern "C" fn(Handle, Handle));
        let read = symbol!(
            c"GEOSGeomFromWKB_buf_r",
            unsafe extern "C" fn(Handle, *const u8, usize) -> Handle
        );
        let valid = symbol!(
            c"GEOSisValid_r",
            unsafe extern "C" fn(Handle, Handle) -> c_char
        );
        let sequence = symbol!(
            c"GEOSCoordSeq_copyFromBuffer_r",
            unsafe extern "C" fn(Handle, *const f64, u32, i32, i32) -> Handle
        );
        let ccw = symbol!(
            c"GEOSCoordSeq_isCCW_r",
            unsafe extern "C" fn(Handle, Handle, *mut c_char) -> i32
        );
        let free_sequence = symbol!(
            c"GEOSCoordSeq_destroy_r",
            unsafe extern "C" fn(Handle, Handle)
        );
        let point = symbol!(
            c"GEOSGeom_createPointFromXY_r",
            unsafe extern "C" fn(Handle, f64, f64) -> Handle
        );
        let contains = symbol!(c"GEOSContains_r", Test);
        let covers = symbol!(c"GEOSCovers_r", Test);
        // SAFETY: no arguments, fresh owned thread-local GEOS context.
        let context = unsafe { init() };
        if context.is_null() {
            return Err(unavailable());
        }
        Ok(Self {
            _library: library,
            context,
            finish,
            destroy,
            read,
            valid,
            sequence,
            ccw,
            free_sequence,
            point,
            contains,
            covers,
            predicate,
            areas: Vec::new(),
        })
    }

    fn add(&mut self, zone: &Zone) -> Outcome<()> {
        let bytes = zone.wkb();
        // SAFETY: valid context and byte slice for the entire call.
        let area = unsafe { (self.read)(self.context, bytes.as_ptr(), bytes.len()) };
        if area.is_null() {
            return Err(Fault::new(Failure::InvalidZone, "cannot read zone"));
        }
        self.areas.push(area);
        // SAFETY: area belongs to this live context. Both invalid and
        // exceptional results must reject, even if the dataset has no rows.
        if unsafe { (self.valid)(self.context, area) } != 1 {
            return Err(Fault::new(Failure::InvalidZone, "invalid topology"));
        }
        Ok(())
    }

    /// Check the complete polygon (including interactions between parts)
    /// and normalize ring order for RFC 7946 without changing coordinates.
    pub(super) fn orient(
        &self,
        wkb: &[u8],
        parts: &mut [geox::spatial::Polygon],
    ) -> Result<(), String> {
        // SAFETY: the parser has consumed this full WKB slice. The geometry
        // lives through the validity check and is released even on exception.
        unsafe {
            let geom = (self.read)(self.context, wkb.as_ptr(), wkb.len());
            if geom.is_null() {
                return Err("invalid WKB polygon".into());
            }
            let valid = (self.valid)(self.context, geom);
            (self.destroy)(self.context, geom);
            if valid != 1 {
                return Err("invalid polygon topology".into());
            }
        }
        for part in parts {
            for (i, ring) in part.iter_mut().enumerate() {
                let mut ccw = 0;
                // SAFETY: each bounded ring is a contiguous array of XY pairs.
                // GEOS copies those pairs into a fresh sequence owned here.
                unsafe {
                    let sequence = (self.sequence)(
                        self.context,
                        ring.as_ptr().cast(),
                        ring.len() as u32,
                        0,
                        0,
                    );
                    if sequence.is_null() {
                        return Err("cannot copy ring".into());
                    }
                    let ok = (self.ccw)(self.context, sequence, &mut ccw);
                    (self.free_sequence)(self.context, sequence);
                    if ok != 1 {
                        return Err("cannot orient ring".into());
                    }
                }
                if (ccw != 0) != (i == 0) {
                    ring.reverse();
                }
            }
        }
        Ok(())
    }

    fn matches(&self, test: Test, index: usize, x: f64, y: f64) -> Result<bool, String> {
        let area = self.areas.get(index).ok_or("unknown zone")?;
        // SAFETY: the context and area are live and the point is destroyed
        // exactly once after the predicate, including on GEOS exception.
        let result = unsafe {
            let point = (self.point)(self.context, x, y);
            if point.is_null() {
                return Err("point creation failed".into());
            }
            let result = test(self.context, *area, point);
            (self.destroy)(self.context, point);
            result
        };
        match result {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err("GEOS predicate failed".into()),
        }
    }

    pub fn probe(predicate: Predicate) -> Outcome<Self> {
        let mut session = Self::open(predicate)?;
        // Verify edge semantics independently of any user polygon.
        let example =
            Zone::parse("probe", "[[[0,0],[4,0],[0,4],[0,0]]]").map_err(|_| unavailable())?;
        session.add(&example)?;
        if session.matches(session.contains, 0, 1., 1.) != Ok(true)
            || session.matches(session.contains, 0, 2., 2.) != Ok(false)
            || session.matches(session.covers, 0, 2., 2.) != Ok(true)
            || session.matches(session.covers, 0, 3., 3.) != Ok(false)
        {
            return Err(unavailable());
        }
        let example = session.areas.pop().expect("probe geometry");
        // SAFETY: remove the owned probe before assigning user ordinals.
        unsafe {
            (session.destroy)(session.context, example);
        }
        Ok(session)
    }

    pub fn new(query: &JoinQuery) -> Outcome<Self> {
        validate(&query.zones).map_err(|err| Fault::new(Failure::InvalidZone, err))?;
        let mut session = Self::probe(query.predicate)?;
        for zone in &query.zones {
            session.add(zone)?;
        }
        Ok(session)
    }

    /// The caller passes a new DuckDB scalar function for MATCHES.
    pub unsafe fn attach(self, function: ffi::duckdb_scalar_function) {
        unsafe extern "C" fn free(data: Handle) {
            // SAFETY: DuckDB calls this exactly once with the transferred Box.
            unsafe {
                drop(Box::from_raw(data.cast::<Session>()));
            }
        }
        // SAFETY: function is live, ownership transfers to its extra info.
        unsafe {
            ffi::duckdb_scalar_function_set_extra_info(
                function,
                Box::into_raw(Box::new(self)).cast(),
                Some(free),
            );
        }
    }
}

unsafe extern "C" fn matches_chunk(
    info: ffi::duckdb_function_info,
    input: ffi::duckdb_data_chunk,
    output: ffi::duckdb_vector,
) {
    guard_with_marker(info, "geox-spatial: ", || {
        // SAFETY: MATCHES defines the input and output types. The single-thread
        // engine registered this function with a Session for this job.
        let (session, x, y, index, mut out) = unsafe {
            (
                &*ffi::duckdb_scalar_function_get_extra_info(info).cast::<Session>(),
                Column::<f64>::new(input, 0),
                Column::<f64>::new(input, 1),
                Column::<i32>::new(input, 2),
                Output::<bool>::new(input, output),
            )
        };
        let test = match session.predicate {
            Predicate::Within => session.contains,
            Predicate::Covers => session.covers,
        };
        for row in 0..out.rows {
            let value = match (x.get(row), y.get(row), index.get(row)) {
                (Some(x), Some(y), Some(index)) => {
                    Some(session.matches(test, index as usize, x, y)?)
                }
                _ => None,
            };
            out.set(row, value);
        }
        Ok(())
    });
}
