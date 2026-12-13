//! Web server for the rusted-punk rules engine (M7, #47). The engine knows
//! nothing about this crate; everything web- and database-related lives here.

pub mod access;
pub mod api;
pub mod app;
pub mod config;
pub mod db;
pub mod encounters;
pub mod local;
pub mod loot;
pub mod model;
pub mod news;
pub mod repo;
pub mod service;
pub mod view;
pub mod web;

pub use app::{router, serve, AppState};
pub use config::Config;
