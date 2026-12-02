//! # Pakaian Dinas Module
//!
//! Module for managing official uniforms (Pakaian Dinas) for government employees.
//! Migrated from simpel_laravel with full Rust implementation.
//!
//! ## Features
//! - Master data management (jenis, spesifikasi, subspesifikasi, ukuran)
//! - Request management (pengajuan) with multi-level approval workflow
//! - Employee size tracking integrated with MySIMKARI
//! - Report generation for uniform distribution

pub mod gambar;
pub mod handlers;
pub mod impor_profil;
pub mod impor_ukuran;
pub mod models;
pub mod notifikasi;
pub mod pdf_export;
pub mod repository;
pub mod scope;
pub mod services;
pub mod validasi_ukuran;
pub mod xlsx_export;
pub mod xlsx_ukuran;

pub use gambar::handlers::*;
pub use handlers::*;
pub use repository::*;
pub use services::*;
