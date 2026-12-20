//! Shared model package logic for decarabia and embedded applications.

pub mod capacity;
pub mod catalog;
pub mod draft;
#[cfg(feature = "hub")]
pub mod github;
#[cfg(feature = "hub")]
pub mod hub;
pub mod integrity;
pub mod manifest;
pub mod offline;
pub mod platform;
pub mod repair;
pub mod resolve;
pub mod resume;
pub mod store;
pub mod terms;
