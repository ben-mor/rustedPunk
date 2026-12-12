//! Web server for the rusted-punk rules engine (M7, #47). The engine knows
//! nothing about this crate; everything web- and database-related lives here.

pub mod access;
pub mod app;
pub mod config;
pub mod db;
pub mod model;
pub mod repo;
pub mod view;

pub use app::{router, serve, AppState};
pub use config::Config;
