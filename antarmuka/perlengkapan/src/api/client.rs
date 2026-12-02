//! Unified HTTP client for the Perlengkapan API.
//!
//! All API functions in `crate::api::*` go through this module. There is one
//! canonical error type (`AppError`), one auth token source, and one request
//! pipeline that translates status codes into typed errors.

use gloo_net::http::{Request, RequestBuilder};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::api::error::{AppError, AppResult};

pub const API_BASE: &str = "/api/v1/perlengkapan";

const AUTH_TOKEN_KEY: &str = "auth_token";

pub fn get_auth_token() -> Option<String> {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|s| s.get_item(AUTH_TOKEN_KEY).ok().flatten())
        .filter(|t| !t.is_empty())
}

pub fn require_auth_token() -> AppResult<String> {
    get_auth_token().ok_or_else(|| {
        AppError::auth("Sesi Anda telah berakhir. Silakan login kembali melalui portal.")
    })
}

fn full_url(path: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") || path.starts_with(API_BASE) {
        path.to_string()
    } else if path.starts_with('/') {
        format!("{API_BASE}{path}")
    } else {
        format!("{API_BASE}/{path}")
    }
}

async fn parse_response<T: DeserializeOwned>(resp: gloo_net::http::Response) -> AppResult<T> {
    let status = resp.status();
    if !(200..300).contains(&status) {
        let body = resp.text().await.unwrap_or_default();
        return Err(AppError::from_status(status, &body));
    }
    resp.json::<T>().await.map_err(AppError::from)
}

async fn parse_response_raw(resp: gloo_net::http::Response) -> AppResult<String> {
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(AppError::from_status(status, &body));
    }
    Ok(body)
}

pub async fn api_get<T: DeserializeOwned>(path: &str) -> AppResult<T> {
    let token = require_auth_token()?;
    let url = full_url(path);

    let resp = Request::get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(AppError::from)?;

    parse_response(resp).await
}

/// GET a file (an image, a spreadsheet) as raw bytes, with the JWT attached. A plain `<img src>` or
/// link cannot carry the `Authorization` header, so such files go through here and a blob URL.
pub async fn api_get_binary(path: &str) -> AppResult<Vec<u8>> {
    let token = require_auth_token()?;
    let url = full_url(path);

    let resp = Request::get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .send()
        .await
        .map_err(AppError::from)?;

    let status = resp.status();
    if !(200..300).contains(&status) {
        let body = resp.text().await.unwrap_or_default();
        return Err(AppError::from_status(status, &body));
    }

    resp.binary().await.map_err(AppError::from)
}

/// PUT one file as `multipart/form-data` (field `file`) and parse the JSON answer.
pub async fn api_put_file<T: DeserializeOwned>(path: &str, file: &web_sys::File) -> AppResult<T> {
    kirim_berkas(Request::put(&full_url(path)), file).await
}

/// GET a file and ALSO the name the server gave it (`Content-Disposition`), with the JWT attached.
/// The server names a download after what it holds (campaign, satker); a name written again on the
/// screen would drift from it, and two downloads for one satker would both end up "(1)".
pub async fn api_get_file(path: &str) -> AppResult<(Vec<u8>, Option<String>)> {
    let token = require_auth_token()?;
    let url = full_url(path);

    let resp = Request::get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .send()
        .await
        .map_err(AppError::from)?;

    let status = resp.status();
    if !(200..300).contains(&status) {
        let body = resp.text().await.unwrap_or_default();
        return Err(AppError::from_status(status, &body));
    }

    let nama = resp
        .headers()
        .get("content-disposition")
        .and_then(|h| nama_dari_content_disposition(&h));
    let isi = resp.binary().await.map_err(AppError::from)?;
    Ok((isi, nama))
}

/// `filename="…"` dari header `Content-Disposition`, hanya bila aman dipakai sebagai nama berkas
/// (tanpa pemisah jalur atau karakter kontrol): header datang dari jaringan.
pub fn nama_dari_content_disposition(header: &str) -> Option<String> {
    let nilai = header.split("filename=").nth(1)?.trim();
    let nama = match nilai.strip_prefix('"') {
        Some(sisa) => sisa.split('"').next()?,
        None => nilai.split(';').next()?.trim(),
    };
    let aman = !nama.is_empty()
        && nama.len() <= 120
        && !nama.contains(['/', '\\'])
        && !nama.chars().any(char::is_control);
    aman.then(|| nama.to_string())
}

/// POST one file as `multipart/form-data` (field `file`) and parse the JSON answer.
pub async fn api_post_file<T: DeserializeOwned>(path: &str, file: &web_sys::File) -> AppResult<T> {
    kirim_berkas(Request::post(&full_url(path)), file).await
}

/// Shared body of the two upload calls above.
///
/// No `Content-Type` is set by hand: the browser writes it with the multipart boundary, and a
/// hand-written one without the boundary makes the server reject the body.
async fn kirim_berkas<T: DeserializeOwned>(
    permintaan: RequestBuilder,
    file: &web_sys::File,
) -> AppResult<T> {
    let token = require_auth_token()?;
    let form = web_sys::FormData::new()
        .map_err(|_| AppError::Network("Peramban tidak dapat menyiapkan berkas".to_string()))?;
    form.append_with_blob_and_filename("file", file, &file.name())
        .map_err(|_| AppError::Network("Peramban tidak dapat menyiapkan berkas".to_string()))?;

    let resp = permintaan
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/json")
        .body(form)
        .map_err(AppError::from)?
        .send()
        .await
        .map_err(AppError::from)?;

    parse_response(resp).await
}

/// POST a JSON body and consume the response as raw bytes. Used by the
/// `/admin/templates/{id}/preview` flow where the response is a rendered
/// PDF/DOCX/XLSX blob the caller drops into a blob URL + `<iframe>`.
pub async fn api_post_binary<B: Serialize + ?Sized>(path: &str, body: &B) -> AppResult<Vec<u8>> {
    let token = require_auth_token()?;
    let url = full_url(path);

    let resp = Request::post(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .json(body)
        .map_err(AppError::from)?
        .send()
        .await
        .map_err(AppError::from)?;

    let status = resp.status();
    if !(200..300).contains(&status) {
        let body = resp.text().await.unwrap_or_default();
        return Err(AppError::from_status(status, &body));
    }

    resp.binary().await.map_err(AppError::from)
}

pub async fn api_post<B: Serialize + ?Sized, T: DeserializeOwned>(
    path: &str,
    body: &B,
) -> AppResult<T> {
    let token = require_auth_token()?;
    let url = full_url(path);

    let resp = Request::post(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .json(body)
        .map_err(AppError::from)?
        .send()
        .await
        .map_err(AppError::from)?;

    parse_response(resp).await
}

pub async fn api_post_empty<T: DeserializeOwned>(path: &str) -> AppResult<T> {
    let token = require_auth_token()?;
    let url = full_url(path);

    let resp = Request::post(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(AppError::from)?;

    parse_response(resp).await
}

/// PATCH with no request body (e.g. flipping a flag on the server). Used by
/// the notifikasi center to mark a single notification as read.
pub async fn api_patch_empty<T: DeserializeOwned>(path: &str) -> AppResult<T> {
    let token = require_auth_token()?;
    let url = full_url(path);

    let resp = Request::patch(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(AppError::from)?;

    parse_response(resp).await
}

pub async fn api_put<B: Serialize + ?Sized, T: DeserializeOwned>(
    path: &str,
    body: &B,
) -> AppResult<T> {
    let token = require_auth_token()?;
    let url = full_url(path);

    let resp = Request::put(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .json(body)
        .map_err(AppError::from)?
        .send()
        .await
        .map_err(AppError::from)?;

    parse_response(resp).await
}

/// DELETE whose reply carries a body (e.g. the freshly reloaded roster).
pub async fn api_delete<T: DeserializeOwned>(path: &str) -> AppResult<T> {
    let token = require_auth_token()?;
    let url = full_url(path);

    let resp = Request::delete(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(AppError::from)?;

    parse_response(resp).await
}

pub async fn api_delete_empty(path: &str) -> AppResult<()> {
    let token = require_auth_token()?;
    let url = full_url(path);

    let resp = Request::delete(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .send()
        .await
        .map_err(AppError::from)?;

    let _ = parse_response_raw(resp).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Legacy aliases — to be removed as call sites are migrated to the functions
// above. These exist so the tree keeps compiling during the incremental port.
// ---------------------------------------------------------------------------

#[cfg(target_arch = "wasm32")]
pub async fn auth_get_json<T: DeserializeOwned>(url: &str) -> AppResult<T> {
    let token = require_auth_token()?;
    let resp = Request::get(url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(AppError::from)?;
    parse_response(resp).await
}

#[cfg(target_arch = "wasm32")]
pub async fn auth_get_binary(url: &str) -> AppResult<Vec<u8>> {
    let token = require_auth_token()?;
    let resp = Request::get(url)
        .header("Authorization", &format!("Bearer {token}"))
        .send()
        .await
        .map_err(AppError::from)?;
    let status = resp.status();
    if !(200..300).contains(&status) {
        let body = resp.text().await.unwrap_or_default();
        return Err(AppError::from_status(status, &body));
    }
    resp.binary().await.map_err(AppError::from)
}

#[cfg(target_arch = "wasm32")]
pub async fn auth_post_json<B: Serialize + ?Sized, T: DeserializeOwned>(
    url: &str,
    body: &B,
) -> AppResult<T> {
    let token = require_auth_token()?;
    let resp = Request::post(url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .json(body)
        .map_err(AppError::from)?
        .send()
        .await
        .map_err(AppError::from)?;
    parse_response(resp).await
}

#[cfg(target_arch = "wasm32")]
pub async fn auth_put_json<B: Serialize + ?Sized, T: DeserializeOwned>(
    url: &str,
    body: &B,
) -> AppResult<T> {
    let token = require_auth_token()?;
    let resp = Request::put(url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .json(body)
        .map_err(AppError::from)?
        .send()
        .await
        .map_err(AppError::from)?;
    parse_response(resp).await
}

#[cfg(target_arch = "wasm32")]
pub async fn auth_delete_json<T: DeserializeOwned>(url: &str) -> AppResult<T> {
    let token = require_auth_token()?;
    let resp = Request::delete(url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(AppError::from)?;
    parse_response(resp).await
}
