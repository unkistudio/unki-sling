//! Configuration, paths and SQLite persistence.

pub mod db;
pub mod models;
pub mod paths;
pub mod store;

pub use db::Database;
pub use paths::AppPaths;
pub use store::Store;
