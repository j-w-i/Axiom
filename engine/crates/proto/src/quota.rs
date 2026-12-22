//! How much of each account's plan is used, as its program says; and a run that ended at a limit.

use serde::{Deserialize, Serialize};

use crate::Provenance;

/// How long a plan's window is, in words that sort: the figure is in [`PlanWindow::minutes`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowKind {
    /// Hours, up to a day.
    Session,
    Week,
    Month,
    /// Another length, or not said.
    #[default]
    #[serde(other)]
    Other,
}

/// One window of a plan. What is absent was never said.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanWindow {
    /// The same for the same window of an account.
    pub id: String,
    /// For a person: "5 hours".
    pub name: String,
    #[serde(default)]
    pub kind: WindowKind,
    /// 0 to 1. Absent also when `resets_at` has passed: what was used since then is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<f64>,
    /// Milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
    /// How long it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    /// Nothing more is done until it resets.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reached: bool,
    pub provenance: Provenance,
    /// When it was said, in milliseconds since 1970.
    pub at: u64,
}

/// What is known of one account's plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountLimits {
    /// [`crate::Execution::harness`].
    pub harness: String,
    /// Absent: the account its program is signed in to by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    pub windows: Vec<PlanWindow>,
}

/// What a run ended at, where its program named that as a value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitStop {
    /// [`PlanWindow::name`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    /// Milliseconds since 1970. Absent: it is not known when it goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
    /// No window of a plan: the account cannot be billed, which no waiting mends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub billing: bool,
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn a_run_that_ended_before_limits_were_told_still_reads() {
        let old = r#"{"type":"run.ended","run":"r","outcome":"failed","error":"w"}"#;
        let b: Body = serde_json::from_str(old).unwrap();
        let Body::RunEnded { limit: None, .. } = &b else { panic!("{b:?}") };
        assert_eq!(serde_json::to_string(&b).unwrap(), old);
    }

    #[test]
    fn a_window_of_a_kind_that_is_not_known_is_another() {
        let w = r#"{"id":"a","name":"n","kind":"decade","provenance":"reported","at":1}"#;
        let w: PlanWindow = serde_json::from_str(w).unwrap();
        assert_eq!((w.kind, w.used, w.reached), (WindowKind::Other, None, false));
    }
}
