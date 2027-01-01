use super::{
    compile_pings, compile_query, failure, job, rows, run_fixture, Failure, Folder, Job, Reply,
};
use serde_json::json;
use std::fmt::Write;
use std::path::Path;

fn compile(folder: &Folder, name: &str, source: &str) -> Job {
    let format = name.split_once('.').unwrap().1;
    let manifest = include_str!("../../../fixtures/first-run/geox.toml")
        .replace("pings.csv", name)
        .replace("\"csv\"", &format!("\"{format}\""))
        .replace("lon = ", "id = \"Int64\"\nlon = ")
        .replace("Float64?", "Float64");
    let path = folder.write("geox.toml", manifest);
    let mut request = job(folder.path(name), &[], "", &[]);
    request.query = compile_query(Path::new(&path), source);
    request
}

#[test]
fn all_float_comparisons_match_rust_on_csv_and_parquet() {
    let folder = Folder::new();
    let values = [
        f64::NEG_INFINITY,
        -f64::MAX,
        -1.0,
        -5e-324,
        -0.0,
        0.0,
        5e-324,
        1.0,
        1.0_f64.next_up(),
        f64::MAX,
        f64::INFINITY,
        f64::NAN,
    ];
    let mut csv = String::from("id,lon,lat\n");
    let mut tuples = Vec::new();
    let mut expected = Vec::new();
    for x in values {
        for y in values {
            let id = expected.len();
            writeln!(csv, "{id},{x:e},{y:e}").unwrap();
            tuples.push(format!("({id}, '{x:e}'::DOUBLE, '{y:e}'::DOUBLE)"));
            expected.push(json!([
                id,
                x == y,
                x != y,
                x < y,
                x <= y,
                x > y,
                x >= y,
                x.is_nan(),
                -x >= 1.0 || x.is_nan() || y.is_nan() || x < y
            ]));
        }
    }
    folder.write("pairs.csv", csv);
    folder.parquet(
        "pairs.parquet",
        &format!(
            "SELECT * FROM (VALUES {}) t(id, lon, lat)",
            tuples.join(", ")
        ),
    );
    let source = "from pings
        |> derive eq = lon == lat |> derive ne = lon != lat
        |> derive lt = lon < lat |> derive le = lon <= lat
        |> derive gt = lon > lat |> derive ge = lon >= lat
        |> derive nan = lon != lon
        |> derive nested = -lon >= 1 or not (lon >= lat)
        |> select id, eq, ne, lt, le, gt, ge, nan, nested";
    for name in ["pairs.csv", "pairs.parquet"] {
        let request = compile(&folder, name, source);
        let mut actual = rows(&request).unwrap();
        actual
            .as_array_mut()
            .unwrap()
            .sort_by_key(|r| r[0].as_u64().unwrap());
        assert_eq!(actual.as_array().unwrap(), &expected, "{name}");
    }
}

#[test]
fn float_filters_handle_nan_infinities_signed_zero_and_missing_values() {
    let folder = Folder::new();
    let mut request = compile_pings(
        "from pings |> filter is_present(lon) and is_present(lat)
         |> filter not (lon <= lat) or lon == -0.0
         |> derive unordered = lon != lon or lat != lat
         |> summarize n = count() by unordered",
    );
    request.input.path = folder.write(
        "pings.csv",
        "lon,lat\nNaN,2\n0,0\n-0,1\n2,NaN\ninf,1\n-inf,2\n,NaN\nNaN,\n",
    );
    let Reply::Done {
        input_rows,
        processed_rows,
        groups,
        mut rows,
        ..
    } = run_fixture(&request).unwrap()
    else {
        panic!("expected counts")
    };
    assert_eq!((input_rows, processed_rows, groups), (8, 5, Some(2)));
    rows.sort_by_key(|r| r[0].as_bool().unwrap());
    assert_eq!(json!(rows), json!([[false, 3], [true, 2]]));
}

#[test]
fn filters_preserve_validation_at_the_stage_that_owns_it() {
    let folder = Folder::new();
    let source = "from pings |> derive p = point(lon, lat)
                  |> filter lon <= 180 |> select id";
    let mut request = compile(&folder, "late.csv", source);
    request.preview_limit = Some(1);
    for (last, reason) in [
        ("NaN", Failure::Coordinate),
        ("inf", Failure::Coordinate),
        ("1e999", Failure::Schema),
        ("", Failure::Schema),
    ] {
        folder.write(
            "late.csv",
            format!("id,lon,lat\n{}2,{last},0\n", "1,0,0\n".repeat(4096)),
        );
        assert_eq!(failure(&request).0, reason, "{last}");
    }
    // An earlier filter can legitimately exclude invalid coordinates.
    folder.write("late.csv", "id,lon,lat\n1,0,0\n2,NaN,0\n3,inf,0\n");
    let before = compile(
        &folder,
        "late.csv",
        "from pings |> filter lon <= 180 |> derive p = point(lon, lat) |> select id",
    );
    assert_eq!(rows(&before).unwrap(), json!([[1]]));

    // Comparing a non-finite number is legal, publishing it is still an error.
    let mut published = compile(
        &folder,
        "late.csv",
        "from pings |> filter lon >= 0 |> select lon",
    );
    published.preview_limit = Some(1);
    assert_eq!(failure(&published).0, Failure::Engine);
}
