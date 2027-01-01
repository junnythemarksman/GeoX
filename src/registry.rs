//! The builtin functions of GeoX. This table is the single source for type
//! checking and documentation. Its text states the language contract of
//! `spec/first-run.md` and must not suggest that a backend exists.

use crate::diagnostics::Code;

/// Latitude in degrees at the square Web Mercator map edge, atan(sinh(pi)).
pub const WEB_MERCATOR_MAX_LATITUDE: f64 = 85.051_128_779_806_6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinId {
    IsPresent,
    Point,
    H3,
    Count,
    WebMercator,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Param {
    pub name: &'static str,
    pub accepts: ParamType,
    /// The type as the documentation writes it. A `?` marks a nullable type.
    pub type_name: &'static str,
    pub description: &'static str,
}

/// What a parameter accepts. Only `Any` accepts a nullable value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamType {
    /// A value of any type.
    Any,
    /// An Int64 or Float64 in `[-max, max]`. The range is checked before an
    /// Int64 is converted, so the conversion is always exact.
    Degrees {
        max: i16,
    },
    Point,
    /// An integer in `[min, max]` that is known at compile time.
    ConstantInteger {
        min: i64,
        max: i64,
    },
}

/// What a call returns. No builtin returns null.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReturnType {
    Bool,
    Int64,
    Point,
    /// A cell at the resolution that the last argument gives.
    H3Cell,
    WebMercator,
}

/// A code that a call of the builtin can cause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltinDiagnostic {
    pub code: Code,
    pub condition: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Builtin {
    pub id: BuiltinId,
    pub name: &'static str,
    /// The published identifier. It never changes, even if `name` does.
    pub operator_id: &'static str,
    /// In positional order. Every parameter is required.
    pub params: &'static [Param],
    pub returns: ReturnType,
    /// The result type as the documentation writes it.
    pub result_type: &'static str,
    /// True when the call is allowed only as a `summarize` value.
    pub aggregate: bool,
    pub summary: &'static str,
    pub null_behavior: &'static str,
    /// One statement per element.
    pub semantics: &'static [&'static str],
    /// Only codes specific to this builtin. Errors that any call can have,
    /// such as an unknown field in an argument, are not listed.
    pub diagnostics: &'static [BuiltinDiagnostic],
    /// What a call does besides returning its result.
    pub effects: &'static [&'static str],
    /// Complete programs in the canonical layout.
    pub examples: &'static [&'static str],
}

impl Builtin {
    /// Such as `point(lon: Float64, lat: Float64) -> Point<OGC:CRS84>`.
    pub fn signature(&self) -> String {
        let params: Vec<String> = self
            .params
            .iter()
            .map(|param| format!("{}: {}", param.name, param.type_name))
            .collect();
        format!(
            "{}({}) -> {}",
            self.name,
            params.join(", "),
            self.result_type
        )
    }
}

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        id: BuiltinId::IsPresent,
        name: "is_present",
        operator_id: "is_present",
        params: &[Param {
            name: "value",
            accepts: ParamType::Any,
            type_name: "T?",
            description: "The value to test. T stands for any type.",
        }],
        returns: ReturnType::Bool,
        result_type: "Bool",
        aggregate: false,
        summary: "Test that a value is not null.",
        null_behavior: "Returns false for null and true for any other value. \
                        The result is never null.",
        semantics: &[
            "Zero is a present value.",
            "In a filter, is_present(field) makes that field non-null for later stages. \
             Several such tests joined with `and` do so for each tested field.",
        ],
        diagnostics: &[],
        effects: &[],
        examples: &["from pings\n\
                     |> filter is_present(lon) and is_present(lat)\n"],
    },
    Builtin {
        id: BuiltinId::Point,
        name: "point",
        operator_id: "point",
        params: &[
            Param {
                name: "lon",
                accepts: ParamType::Degrees { max: 180 },
                type_name: "Float64 or Int64",
                description: "Longitude in degrees, finite and from -180 to 180.",
            },
            Param {
                name: "lat",
                accepts: ParamType::Degrees { max: 90 },
                type_name: "Float64 or Int64",
                description: "Latitude in degrees, finite and from -90 to 90.",
            },
        ],
        returns: ReturnType::Point,
        result_type: "Point<OGC:CRS84>",
        aggregate: false,
        summary: "Build a geographic point from a longitude and a latitude.",
        null_behavior: "Both arguments must be non-null. Filter nullable fields with \
                        is_present first. The result is never null.",
        semantics: &[
            "The axis order is longitude, then latitude. Name the arguments to avoid a swap.",
            "A swap goes unnoticed when both values are valid latitudes.",
            "An invalid coordinate fails the run. It is never dropped or clamped.",
        ],
        diagnostics: &[
            BuiltinDiagnostic {
                code: Code::TypeOutOfRange,
                condition: "A constant coordinate is outside its allowed range.",
            },
            BuiltinDiagnostic {
                code: Code::TypeNullable,
                condition: "An argument is nullable.",
            },
            BuiltinDiagnostic {
                code: Code::DataCoordinateOutOfRange,
                condition: "A coordinate in the input data is outside its allowed range.",
            },
        ],
        effects: &[],
        examples: &["from pings\n\
                     |> filter is_present(lon) and is_present(lat)\n\
                     |> derive position = point(lon: lon, lat: lat)\n"],
    },
    Builtin {
        id: BuiltinId::H3,
        name: "h3",
        operator_id: "h3",
        params: &[
            Param {
                name: "position",
                accepts: ParamType::Point,
                type_name: "Point<OGC:CRS84>",
                description: "The point to locate, as built by point.",
            },
            Param {
                name: "resolution",
                accepts: ParamType::ConstantInteger { min: 0, max: 15 },
                type_name: "Int64",
                description: "The H3 resolution, a compile-time integer from 0 to 15.",
            },
        ],
        returns: ReturnType::H3Cell,
        result_type: "H3Cell<resolution>",
        aggregate: false,
        summary: "Find the H3 cell that contains a point.",
        null_behavior: "Both arguments must be non-null. The result is never null.",
        semantics: &[
            "The resolution is part of the result type, so h3(position, resolution: 2) \
             returns an H3Cell<2>.",
            "A higher resolution means smaller cells.",
            "Cells sort by ascending H3 index.",
            "JSON output holds a cell as a lowercase hexadecimal string.",
        ],
        diagnostics: &[BuiltinDiagnostic {
            code: Code::TypeOutOfRange,
            condition: "The resolution is outside 0 to 15.",
        }],
        effects: &[],
        examples: &["from pings\n\
                     |> filter is_present(lon) and is_present(lat)\n\
                     |> derive position = point(lon: lon, lat: lat)\n\
                     |> derive cell = h3(position, resolution: 2)\n"],
    },
    Builtin {
        id: BuiltinId::Count,
        name: "count",
        operator_id: "count_rows",
        params: &[],
        returns: ReturnType::Int64,
        result_type: "Int64",
        aggregate: true,
        summary: "Count the rows of each group.",
        null_behavior: "Counts every row, whether or not its fields are null. \
                        The result is never null.",
        semantics: &[
            "A call is allowed only as a summarize value.",
            "Repeated rows all count.",
            "The result is a number of rows. It is not a number of people, devices, \
             visits or trips.",
        ],
        diagnostics: &[],
        effects: &[],
        examples: &["from pings\n\
                     |> filter is_present(lon) and is_present(lat)\n\
                     |> derive position = point(lon: lon, lat: lat)\n\
                     |> derive cell = h3(position, resolution: 2)\n\
                     |> summarize events = count() by cell\n\
                     |> sort cell\n"],
    },
    Builtin {
        id: BuiltinId::WebMercator,
        name: "web_mercator",
        operator_id: "web_mercator",
        params: &[Param {
            name: "position",
            accepts: ParamType::Point,
            type_name: "Point<OGC:CRS84>",
            description: "A geographic point within the square Web Mercator map extent.",
        }],
        returns: ReturnType::WebMercator,
        result_type: "Point<EPSG:3857>",
        aggregate: false,
        summary: "Project a geographic point to Web Mercator for map display.",
        null_behavior: "The argument must be non-null. The result is never null.",
        semantics: &[
            "Latitude must be within ±85.0511287798066 degrees, inclusive. Values are never clamped.",
            "JSON output holds x (easting) and y (northing) in projected metres.",
            "Map scale varies with latitude. Projected points cannot be passed to h3.",
        ],
        diagnostics: &[
            BuiltinDiagnostic {
                code: Code::TypeOutOfRange,
                condition: "A constant latitude in a nested point is outside the map extent.",
            },
            BuiltinDiagnostic {
                code: Code::DataProjectionOutOfRange,
                condition: "A geographic point reaching the projection is outside the map extent.",
            },
        ],
        effects: &[],
        examples: &["from pings\n\
                     |> derive map_position = web_mercator(point(lon: 40, lat: 45))\n"],
    },
];

impl BuiltinId {
    pub fn builtin(self) -> &'static Builtin {
        let mut builtins = BUILTINS.iter();
        let found = builtins.find(|builtin| builtin.id == self);
        found.expect("the table holds every builtin")
    }
}

pub fn lookup(name: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|builtin| builtin.name == name)
}

/// The builtins whose documentation contains every word of `query`, ignoring
/// case. Those with a word in their name come first. Ties keep table order.
pub fn search(query: &str) -> Vec<&'static Builtin> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<&Builtin> = BUILTINS
        .iter()
        .filter(|builtin| {
            let text = searchable_text(builtin);
            words.iter().all(|word| text.contains(word))
        })
        .collect();
    found.sort_by_key(|builtin| !words.iter().any(|word| builtin.name.contains(word)));
    found
}

/// Everything about the builtin but its examples, which name other builtins.
fn searchable_text(builtin: &Builtin) -> String {
    let mut parts = vec![builtin.operator_id, builtin.summary, builtin.null_behavior];
    parts.extend(builtin.semantics);
    parts.extend(builtin.effects);
    parts.extend(builtin.params.iter().map(|param| param.description));
    for diagnostic in builtin.diagnostics {
        parts.extend([diagnostic.code.as_str(), diagnostic.condition]);
    }
    format!("{}\n{}", builtin.signature(), parts.join("\n")).to_lowercase()
}
