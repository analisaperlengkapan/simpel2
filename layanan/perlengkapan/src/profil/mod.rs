//! Profil pegawai pemanggil.
//!
//! The profile menu needs the caller's employee photo. The photo is
//! kepegawaian data (`integrasi.mysimkari_pegawai.foto`, a MySIMKARI file
//! name), and a microfrontend may not read it from Authenc: only the Portal IAM
//! console may call `/api/v1/iam/*`, and `/api/v1/auth/me` is not a domain
//! route. This module is the domain's own door to the same read model.
//!
//! The NIP comes from the validated token, never from the request, so a caller
//! can only read their own photo. That is also why there is no satker scope:
//! the row is the caller's own, and a cross-satker role's own employee row may
//! sit outside the scope it resolves for reading other people.

pub mod handlers;
pub mod repository;

pub use handlers::get_foto_profil;
