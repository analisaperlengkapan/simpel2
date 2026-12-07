//! Static asset URLs.
//!
//! Deliberately NOT in `routes.rs`. That file is the route set, and
//! `tests/e2e/route-coverage.mjs` scrapes EVERY
//! `pub const NAME: &str = "<base>/…"` out of it — file-wide, not per-module —
//! then demands an e2e that visits each one. An asset is not a navigable
//! route, so a logo constant living there made the gate ask for a spec that
//! browses to a PNG. The gate is correct and stays strict: no
//! `allowUncovered` debt, no loosened `excludeSuffix` (a `.png` suffix rule
//! could mask a genuine route later). The constant simply belongs elsewhere.

/// The app is served under `/perlengkapan/simpel/`. Four independent places
/// agree on that prefix: `Trunk.toml` `public_url`, `<base href>` in
/// index.html, the nginx `location /perlengkapan/simpel/` block, and the
/// Dockerfile COPY target `/usr/share/nginx/html/perlengkapan/simpel`.
///
/// Three call sites used to hard-code `/perlengkapan/assets/<logo>.png`,
/// missing the `/simpel` segment. That 404s rather than falling back to the
/// SPA index because nginx's static-asset regex location
/// (`~* \.(wasm|js|css|png|…)$`) matches before any prefix location and has no
/// `try_files`, so it resolves straight against root to a path that does not
/// exist. One constant, so the prefix lives in exactly one place.
///
/// Logo untuk permukaan GELAP (tulisan hampir putih). Untuk permukaan terang pakai [`LOGO_TERANG`].
pub const LOGO: &str = "/perlengkapan/simpel/assets/simpel-logo-kecil.png";

/// The same logo at login size (760px wide, for the login card), for dark surfaces.
pub const LOGO_BESAR: &str = "/perlengkapan/simpel/assets/simpel-logo.png";

/// Logo untuk permukaan TERANG: berkas aslinya, bertulisan abu-abu gelap. Di atas navy ia nyaris
/// tak terbaca, dan versi latar gelap nyaris tak terbaca di atas putih; tema memilih salah satunya.
pub const LOGO_TERANG: &str = "/perlengkapan/simpel/assets/simpel-logo-kecil-terang.png";

/// [`LOGO_TERANG`] pada ukuran halaman masuk.
pub const LOGO_BESAR_TERANG: &str = "/perlengkapan/simpel/assets/simpel-logo-terang.png";
