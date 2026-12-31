//! The builtin functions of GeoX. This table is the single source for type
//! checking and documentation.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinId {
    IsPresent,
    Point,
    H3,
    Count,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Param {
    pub name: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Builtin {
    pub id: BuiltinId,
    pub name: &'static str,
    /// In positional order. Every parameter is required.
    pub params: &'static [Param],
    /// True when the call is allowed only as a `summarize` value.
    pub aggregate: bool,
}

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        id: BuiltinId::IsPresent,
        name: "is_present",
        params: &[Param { name: "value" }],
        aggregate: false,
    },
    Builtin {
        id: BuiltinId::Point,
        name: "point",
        params: &[Param { name: "lon" }, Param { name: "lat" }],
        aggregate: false,
    },
    Builtin {
        id: BuiltinId::H3,
        name: "h3",
        params: &[Param { name: "position" }, Param { name: "resolution" }],
        aggregate: false,
    },
    Builtin {
        id: BuiltinId::Count,
        name: "count",
        params: &[],
        aggregate: true,
    },
];

pub fn lookup(name: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|builtin| builtin.name == name)
}
