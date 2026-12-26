//! Microfrontend registry and management
//!
//! Centralized registry of all available microfrontends in SIMPEL

use serde::{Deserialize, Serialize};

/// Microfrontend application definition
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MicrofrontendApp {
    /// Unique identifier
    pub id: String,
    /// Display name
    pub name: String,
    /// Short description
    pub description: String,
    /// Launch URL
    pub url: String,
    /// Category
    pub category: AppCategory,
    /// Required role to access
    pub required_role: Option<String>,
    /// Status
    pub status: AppStatus,
}

/// Application category
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum AppCategory {
    /// Core prosecution systems
    Prosecution,
    /// Training and education
    Training,
    /// Legal and compliance
    Legal,
    /// Asset management
    Asset,
    /// Intelligence and investigation
    Intelligence,
    /// Supervision and monitoring
    Supervision,
}

impl AppCategory {
    /// Get category display name in Indonesian
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Prosecution => "Penyidikan & Penuntutan",
            Self::Training => "Pendidikan & Pelatihan",
            Self::Legal => "Perdata & Tata Usaha Negara",
            Self::Asset => "Perlengkapan",
            Self::Intelligence => "Intelijen",
            Self::Supervision => "Pengawasan",
        }
    }
}

/// Application status
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum AppStatus {
    /// Application is active and available
    Active,
    /// Application is under maintenance
    Maintenance,
    /// Application is in beta testing
    Beta,
    /// Application is disabled
    Disabled,
}

impl AppStatus {
    /// Check if app is available
    pub fn is_available(&self) -> bool {
        matches!(self, Self::Active | Self::Beta)
    }

    /// Get status badge text
    pub fn badge_text(&self) -> &'static str {
        match self {
            Self::Active => "Aktif",
            Self::Maintenance => "Pemeliharaan",
            Self::Beta => "Beta",
            Self::Disabled => "Nonaktif",
        }
    }
}

/// Microfrontend registry
pub struct MicrofrontendRegistry;

impl MicrofrontendRegistry {
    /// Get all registered applications
    pub fn get_all_apps() -> Vec<MicrofrontendApp> {
        vec![MicrofrontendApp {
            id: "perlengkapan".to_string(),
            name: "SIMPEL".to_string(),
            description: "Sistem Informasi Manajemen Perlengkapan".to_string(),
            url: "/perlengkapan/simpel".to_string(),
            category: AppCategory::Asset,
            required_role: None,
            status: AppStatus::Active,
        }]
    }

    /// Get apps by category
    pub fn get_apps_by_category(category: AppCategory) -> Vec<MicrofrontendApp> {
        Self::get_all_apps()
            .into_iter()
            .filter(|app| app.category == category)
            .collect()
    }

    /// Get app by ID
    pub fn get_app_by_id(id: &str) -> Option<MicrofrontendApp> {
        Self::get_all_apps().into_iter().find(|app| app.id == id)
    }

    /// Get all categories with at least one app
    pub fn get_all_categories() -> Vec<AppCategory> {
        let apps = Self::get_all_apps();
        let mut categories = Vec::new();
        for cat in [
            AppCategory::Prosecution,
            AppCategory::Training,
            AppCategory::Legal,
            AppCategory::Asset,
            AppCategory::Intelligence,
            AppCategory::Supervision,
        ] {
            if apps.iter().any(|a| a.category == cat) {
                categories.push(cat);
            }
        }
        categories
    }
}
