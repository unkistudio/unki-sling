//! Deploy planning, staging and application.

pub mod archive;
pub mod drift;
pub mod paths;
pub mod pipeline;
pub mod plan;
pub mod revisions;
pub mod script;
pub mod stage;

pub use drift::{DriftItem, DriftReport, GuardOutcome};
pub use paths::{join_remote, validate_remote_rel, validate_remote_root};
pub use pipeline::{
    EventSink, LogStream, NoopSink, Pipeline, ResetOutcome, RunOptions, RunOutcome,
    ssh_config_for_server,
};
pub use plan::{DeployPlan, PlannedChange};
pub use script::{ApplyScript, PermissionPlan, build_apply_script, permission_plan};
pub use stage::{StagedFile, StagedTree, stage};
