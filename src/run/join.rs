//! Sequential file-backed join. Both paths are pinned before either worker
//! starts. No child inherits the other dataset's descriptor.

use super::*;

#[derive(Debug, Serialize)]
pub struct JoinInputs {
    left: Snapshot,
    right: Snapshot,
    combined_bytes: u64,
}

#[derive(Debug, Serialize)]
struct Snapshot {
    dataset: String,
    format: Format,
    hash_basis: &'static str,
    hash: String,
    bytes: u64,
    rows: u64,
}

impl Snapshot {
    fn new(dataset: &Dataset, p: &Provenance, rows: u64) -> Self {
        Self {
            dataset: dataset.name.clone(),
            format: dataset.format,
            hash_basis: "sealed_snapshot_after_copy",
            hash: p.input_hash.clone(),
            bytes: p.input_bytes,
            rows,
        }
    }
}

impl Evaluation<'_> {
    pub(super) fn evaluate_join(
        &self,
        mut job: Job,
        left: &fs::File,
        policy: &GrantedPolicy,
        budget: &mut WorkerBudget,
        cancel: &AtomicBool,
    ) -> Result<Validated, Diagnostic> {
        use crate::spatial::{validate, ZoneDataset, MAX_ZONE_BYTES};
        let name = job
            .query
            .join
            .as_ref()
            .and_then(|join| join.dataset.as_deref())
            .ok_or_else(|| broken("has no zone source"))?;
        let dataset = self
            .manifest
            .dataset(name)
            .filter(|d| ZoneDataset::from_manifest(d).is_some())
            .ok_or_else(|| broken("requires a declared zone dataset"))?;
        let right = Evaluation { dataset, ..*self };
        let (right_input, right_pin) = right.input(policy)?;
        let size = |file: &fs::File| {
            file.metadata()
                .map(|m| m.len())
                .map_err(|_| broken("cannot verify a pinned input"))
        };
        let left_bytes = size(left)?;
        let right_bytes = size(&right_pin)?;
        let limit = job.max_input_bytes;
        let combined = left_bytes.saturating_add(right_bytes);
        if combined > limit {
            return Err(Diagnostic {
                expected: Some(json!({"max_input_bytes":limit})),
                actual: Some(json!({"combined_bytes":combined})),
                ..Diagnostic::error(
                    Code::PolicyInputSize,
                    "The combined datasets exceed the effective max_input_bytes limit.",
                )
            });
        }
        if right_bytes > MAX_ZONE_BYTES {
            return Err(right.input_too_large(right_bytes, MAX_ZONE_BYTES));
        }

        // Reserve space for the pinned left file. The right worker checks
        // again on open. Charge its actual sealed length before the next run.
        job.max_input_bytes = (limit - left_bytes).min(MAX_ZONE_BYTES);
        job.zone_scan_for = Some(job.input.format);
        let left_input = std::mem::replace(&mut job.input, right_input);
        let (evidence, zones) =
            match call_worker(self.worker, &mut job, &right_pin, budget, cancel)? {
                Reply::Zones { provenance, zones } => (provenance, zones),
                Reply::Failed { failure, .. } => return Err(right.failure(&job, failure)),
                _ => return Err(broken("returned records instead of zones")),
            };
        if evidence.input_bytes > job.max_input_bytes {
            return Err(right.input_too_large(evidence.input_bytes, job.max_input_bytes));
        }
        if !valid_provenance(&evidence) || validate(&zones).is_err() {
            return Err(broken("sent invalid zone metadata or geometry"));
        }
        let rows = zones.len() as u64;
        job.query.join.as_mut().expect("checked join").zones = zones;
        job.input = left_input;
        job.zone_scan_for = None;
        job.max_input_bytes = limit - evidence.input_bytes;
        let reply = call_worker(self.worker, &mut job, left, budget, cancel)?;
        let mut result = self.accept(job, reply)?;
        let primary = &result.provenance;
        if evidence.worker != primary.worker
            || evidence.duckdb != primary.duckdb
            || evidence.h3o != primary.h3o
        {
            return Err(broken("reported incompatible worker versions for the join"));
        }
        result.join_inputs = Some(JoinInputs {
            left: Snapshot::new(self.dataset, primary, result.counts.input),
            right: Snapshot::new(dataset, &evidence, rows),
            combined_bytes: primary.input_bytes + evidence.input_bytes,
        });
        Ok(result)
    }
}
