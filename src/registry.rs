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
    pub accepts: ParamType,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Builtin {
    pub id: BuiltinId,
    pub name: &'static str,
    /// In positional order. Every parameter is required.
    pub params: &'static [Param],
    pub returns: ReturnType,
    /// True when the call is allowed only as a `summarize` value.
    pub aggregate: bool,
}

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        id: BuiltinId::IsPresent,
        name: "is_present",
        params: &[Param {
            name: "value",
            accepts: ParamType::Any,
        }],
        returns: ReturnType::Bool,
        aggregate: false,
    },
    Builtin {
        id: BuiltinId::Point,
        name: "point",
        params: &[
            Param {
                name: "lon",
                accepts: ParamType::Degrees { max: 180 },
            },
            Param {
                name: "lat",
                accepts: ParamType::Degrees { max: 90 },
            },
        ],
        returns: ReturnType::Point,
        aggregate: false,
    },
    Builtin {
        id: BuiltinId::H3,
        name: "h3",
        params: &[
            Param {
                name: "position",
                accepts: ParamType::Point,
            },
            Param {
                name: "resolution",
                accepts: ParamType::ConstantInteger { min: 0, max: 15 },
            },
        ],
        returns: ReturnType::H3Cell,
        aggregate: false,
    },
    Builtin {
        id: BuiltinId::Count,
        name: "count",
        params: &[],
        returns: ReturnType::Int64,
        aggregate: true,
    },
];

pub fn lookup(name: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|builtin| builtin.name == name)
}
