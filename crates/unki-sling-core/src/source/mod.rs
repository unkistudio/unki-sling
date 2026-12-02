//! Source planning: turn a project directory into a deterministic file list.

mod matcher;
mod planner;

pub use matcher::PathMatcher;
pub use planner::{
    SourceFile, SourceSet, effective_mode, is_text_path, plan_sources, plan_sources_from,
};
