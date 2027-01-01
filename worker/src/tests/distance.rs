use super::{compile_pings, failure, rows, Failure, Folder};

// PROJ geod -I +R=6371008.8 and Euclidean distances between cs2cs
// OGC:CRS84 EPSG:3857 outputs. Inputs below are longitude first.
#[test]
fn distance_matches_proj_on_both_models() {
    let folder = Folder::new();
    for (a, b, sphere, plane) in [
        ("0, 0", "0, 0", 0.0, Some(0.0)),
        ("180, 0", "-180, 0", 0.0, Some(40_075_016.685_578_49)),
        (
            "179, 0",
            "-179, 0",
            222_390.160_467_065_8,
            Some(39_852_377.703_991_94),
        ),
        (
            "40, 45",
            "12, 36",
            2_553_859.358_858_342,
            Some(3_385_281.062_400_441),
        ),
        (
            "-180, -85.0511287798066",
            "180, 85.0511287798066",
            18_914_534.177_246_273,
            Some(56_674_632.109_073_184),
        ),
        ("0, 0", "0.00000001, 0.00000001", 0.001_572_535_905, None),
        (
            "0, 0",
            "179.99999999, 0.00000001",
            20_015_114.440_463_386,
            None,
        ),
        ("45, -30", "-135, 30", 20_015_114.442_035_925, None),
        ("0, 90", "120, 90", 0.0, None),
        ("125, -90", "-28, -90", 0.0, None),
        ("0, 90", "0, -90", 20_015_114.442_035_925, None),
    ] {
        let mut source = format!(
            "from pings |> filter is_present(lon) and is_present(lat)
             |> derive a = point(lon, lat) |> derive b = point({b})
             |> derive arc = great_circle_distance(a, b)
             |> derive reverse = great_circle_distance(b, a)"
        );
        if plane.is_some() {
            source.push_str(" |> derive map = planar_distance(web_mercator(a), web_mercator(b)) |> select arc, reverse, map");
        } else {
            source.push_str(" |> select arc, reverse");
        }
        let mut job = compile_pings(&source);
        job.input.path = folder.write("points.csv", format!("lon,lat\n{}\n", a.replace(' ', "")));
        let row = &rows(&job).unwrap()[0];
        let actual = row[0].as_f64().unwrap();
        assert_eq!(row[0], row[1]);
        assert!((actual - sphere).abs() <= 1e-6, "{a} to {b}: {actual}");
        if sphere == 0.0 {
            assert_eq!(actual, 0.0);
        }
        if let Some(projected) = plane {
            let map = row[2].as_f64().unwrap();
            assert!((map - projected).abs() <= 1e-6, "{a} to {b}: {map}");
        }
    }
}

#[test]
fn distance_preserves_checks_on_both_operands_when_discarded() {
    let folder = Folder::new();
    for (expression, invalid, reason) in [
        (
            "great_circle_distance(point(0, 0), point(lon, lat))",
            "1e308,0",
            Failure::Coordinate,
        ),
        (
            "great_circle_distance(point(lon, lat), point(0, 0))",
            "0,NaN",
            Failure::Coordinate,
        ),
        (
            "planar_distance(web_mercator(point(0, 0)), web_mercator(point(lon, lat)))",
            "0,86",
            Failure::Projection,
        ),
    ] {
        let mut job = compile_pings(&format!(
            "from pings |> filter is_present(lon) and is_present(lat)
             |> derive discarded = {expression} |> filter false |> select lat"
        ));
        job.input.path = folder.write("points.csv", format!("lon,lat\n40,45\n{invalid}\n"));
        job.preview_limit = Some(1);
        assert_eq!(failure(&job).0, reason);
    }
}
