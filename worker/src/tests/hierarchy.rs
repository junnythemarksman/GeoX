//! Exercise the GeoX compiler, SQL callbacks and result embedding together.
//! Expected values come from fixtures/spatial-alpha/h3-reference.c.

use super::{compile_pings as compile, failure, rows, Failure, Folder, Job, Value};

fn hierarchy(res: u64, parent: u64) -> Job {
    let source = format!(
        "from pings
        |> filter is_present(lon) and is_present(lat)
        |> derive pos = point(lon: lon, lat: lat)
        |> derive cell = h3(pos, resolution: {res})
        |> derive parent = h3_parent(cell, resolution: {parent})
        |> derive coarser = h3(pos, resolution: {parent})
        |> derive area = h3_area(cell)
        |> derive ring = h3_boundary(cell)
        |> select cell, parent, coarser, area, ring"
    );
    compile(&source)
}

#[test]
fn h3_ancestors_areas_and_all_boundary_vertices_match_the_c_library() {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../fixtures/spatial-alpha/h3-reference.json"
    ))
    .unwrap();
    let folder = Folder::new();
    for case in cases {
        let mut job = hierarchy(
            case["res"].as_u64().unwrap(),
            case["parent_res"].as_u64().unwrap(),
        );
        job.input.path = folder.write(
            "pings.csv",
            format!("lon,lat\n{},{}\n", case["lon"], case["lat"]),
        );
        let result = rows(&job).unwrap();
        assert_eq!(result.as_array().unwrap().len(), 1);
        let row = &result[0];
        assert_eq!(row[0], case["cell"]);
        assert_eq!(row[1], case["parent"]);
        assert_eq!(row[2], case["coarser"]);
        let area = row[3].as_f64().unwrap();
        let expected = case["area"].as_f64().unwrap();
        assert!(
            (area - expected).abs() <= 1e-7 * expected,
            "area {area} for {case}"
        );
        let ring = row[4].as_array().unwrap();
        let vertices = case["ring"].as_array().unwrap();
        assert_eq!(ring.len(), vertices.len());
        assert_eq!(ring.first(), ring.last());
        for (pair, vertex) in ring.iter().zip(vertices) {
            assert_eq!(pair.as_array().unwrap().len(), 2);
            for axis in 0..2 {
                let delta = pair[axis].as_f64().unwrap() - vertex[axis].as_f64().unwrap();
                assert!(delta.abs() <= 1e-10, "vertex {pair} vs {vertex} for {case}");
            }
        }
    }
}

#[test]
fn h3_polar_limits_only_apply_to_measurements_and_survive_pruning() {
    let folder = Folder::new();
    let source = "from pings |> filter is_present(lon) and is_present(lat)
                  |> derive cell = h3(point(lon, lat), 15)
                  |> derive ancestor = h3_parent(cell, 2)";
    for latitude in [85.001, -85.001, 90.0, -90.0] {
        let path = folder.write("pings.csv", format!("lon,lat\n40,45\n0,{latitude}\n"));
        let mut indices = compile(source);
        indices.input.path.clone_from(&path);
        assert_eq!(rows(&indices).unwrap().as_array().unwrap().len(), 2);
        for function in ["h3_area", "h3_boundary"] {
            let measure = format!("|> derive m = {function}(cell)");
            let mut dropped = compile(&format!(
                "{source} {measure} |> filter false |> select cell"
            ));
            dropped.input.path.clone_from(&path);
            assert_eq!(failure(&dropped).0, Failure::H3Polar);
            let mut preview = compile(&format!("{source} {measure}"));
            preview.input.path.clone_from(&path);
            preview.preview_limit = Some(1);
            assert_eq!(failure(&preview).0, Failure::H3Polar);
            let mut filtered = compile(&format!("{source} |> filter false {measure}"));
            filtered.input.path.clone_from(&path);
            assert!(rows(&filtered).unwrap().as_array().unwrap().is_empty());
        }
    }
}

#[test]
fn h3_callbacks_preserve_coordinate_validation_past_the_preview_limit() {
    let folder = Folder::new();
    let mut job = hierarchy(2, 1);
    job.preview_limit = Some(1);
    job.input.path = folder.write(
        "pings.csv",
        format!("lon,lat\n{}40,91\n", "40,45\n".repeat(3000)),
    );
    assert_eq!(failure(&job).0, Failure::Coordinate);
}
