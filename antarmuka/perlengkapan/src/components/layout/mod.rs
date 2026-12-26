//! Shared layout primitives for Perlengkapan pages.
//!
//! Every page in the refactored codebase wraps its content in `PageLayout`
//! and composes `SectionCard`, `StatCard`, `FormLayout`, `EmptyState`,
//! `LoadingState` and `ErrorState` from this module instead of
//! hand-rolling markup with hex colors or inline styles. Contract tests in
//! `antarmuka/perlengkapan/tests/` enforce that page files only reference
//! these primitives plus `lib_ui::prelude::*`.

mod action_error;
mod empty_state;
mod error_state;
mod form_layout;
mod info_field;
mod loading_state;
mod page_layout;
mod section_card;
mod stat_card;

pub use action_error::ActionError;
pub use empty_state::EmptyState;
pub use error_state::ErrorState;
pub use form_layout::FormField;
pub use info_field::InfoField;
pub use loading_state::LoadingState;
pub use page_layout::{PageBreadcrumb, PageLayout};
pub use section_card::SectionCard;
pub use stat_card::{StatCard, StatTone};
