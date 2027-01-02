//! Stage reference for the syntax and execution rules in spec/types.md.

use geox::diagnostics::Report;
use serde::Serialize;
use serde_json::json;

use super::{unknown_topic, DOCS_VERSION};
use crate::cli::Success;

#[derive(Serialize)]
pub(super) struct Stage {
    pub name: &'static str,
    syntax: &'static str,
    summary: &'static str,
    rules: &'static [&'static str],
    examples: &'static [&'static str],
}

// Every example checks against the same nullable lon/lat fixture.
const COUNTS: &str = include_str!("../../fixtures/first-run/main.geox");

pub(super) const STAGES: &[Stage] = &[
    Stage {
        name: "from",
        syntax: "from <dataset>",
        summary: "Start a pipeline with a dataset declared in geox.toml.",
        rules: &[
            "Use one dataset name, with exact case. The manifest sets field order and types.",
            "Use `geox schema <dataset>` to inspect the declaration without scanning rows.",
        ],
        examples: &["from pings\n"],
    },
    Stage {
        name: "filter",
        syntax: "|> filter <condition>",
        summary: "Keep only rows where a Bool condition is true.",
        rules: &[
            "False and null both discard a row. Confirm the intended missing-data policy first.",
            "A direct is_present(field) test, alone or joined with and, makes that field non-null in later stages only.",
            "Use a later filter for comparisons on nullable fields to avoid null_operand.",
        ],
        examples: &["from pings\n\
                     |> filter is_present(lat)\n\
                     |> filter lat >= 0.0\n"],
    },
    Stage {
        name: "derive",
        syntax: "|> derive <field> = <expression>",
        summary: "Append one field computed from the current row.",
        rules: &[
            "Choose a fresh name. Use a separate stage for each new field.",
            "Aggregate calls belong in summarize. A derived field is never a compile-time constant.",
        ],
        examples: &["from pings\n\
                     |> filter is_present(lon) and is_present(lat)\n\
                     |> derive position = point(lon: lon, lat: lat)\n"],
    },
    Stage {
        name: "spatial_join",
        syntax: "|> spatial_join <field> = within(<point>, <zones>) or |> spatial_join <field> = covers(<zones>, <point>)",
        summary: "Append a String label for every matching point and zone pair.",
        rules: &[
            "Use at most once, before summarize. The point must name a non-null Point<EPSG:3857> field.",
            "zones_3857 takes 1 to 64 label and polygon coordinate string pairs in projected metres, or a declared CSV dataset with non-null String fields label and coordinates.",
            "within excludes boundaries, covers includes them. Overlaps can multiply rows. Unmatched points disappear.",
            "Execution requires GEOS. Inline zones appear in the plan. A CSV join needs permission to read both datasets.",
        ],
        examples: &["from pings\n\
                     |> filter is_present(lon) and is_present(lat)\n\
                     |> derive p = web_mercator(point(lon: lon, lat: lat))\n\
                     |> spatial_join zone = within(p, zones_3857(\"east\", \"[[[0,0],[10,0],[10,10],[0,10],[0,0]]]\"))\n"],
    },
    Stage {
        name: "select",
        syntax: "|> select <field> [, <field> ...]",
        summary: "Keep the listed fields in the given order.",
        rules: &[
            "List one or more distinct visible names. Compute new fields first with derive.",
            "Later stages can only reference fields still in scope.",
        ],
        examples: &["from pings\n|> select lat, lon\n"],
    },
    Stage {
        name: "summarize",
        syntax: "|> summarize <field> = <aggregate> [, ...] by <key> [, ...]",
        summary: "Produce one row per group, with keys first and then aggregates.",
        rules: &[
            "Each value must be a complete aggregate call. count() counts every row, including duplicates.",
            "Use one or more distinct keys. All output names must differ.",
            "Geometries cannot be keys. Nullable and Float64 keys have unspecified grouping behavior and block execution.",
            "Grouping discards any previous sort order.",
        ],
        examples: &[COUNTS],
    },
    Stage {
        name: "sort",
        syntax: "|> sort <field> [asc | desc] [, ...]",
        summary: "Order rows by distinct keys from left to right, ascending by default.",
        rules: &[
            "Include all group keys after summarize, or all visible fields to ensure ties have identical records.",
            "Use non-null Bool, Int64, String, Timestamp<UTC,ms> or H3Cell keys. Nullable and Float64 keys block execution.",
            "Put sort last. A following filter, derive, select or spatial_join has unspecified order and blocks execution.",
        ],
        examples: &[COUNTS],
    },
];

pub fn stage_command(name: &str) -> Result<Success, Report> {
    let stage = STAGES
        .iter()
        .find(|s| s.name == name)
        .ok_or_else(|| unknown_topic("stage", name))?;
    Ok(Success {
        text: format!(
            "{}\n{}\n\n{}\n\n{}",
            stage.syntax,
            stage.summary,
            stage.rules.join("\n"),
            stage.examples.join("\n").trim_end()
        ),
        fields: vec![(
            "docs",
            json!({"schema_version": DOCS_VERSION, "stage": stage}),
        )],
    })
}
