//! `/admin/templates` — list document templates + render a live preview.
//!
//! Lists templates from `GET /admin/templates`, lets the operator pick one,
//! and renders a PDF/DOCX/HTML preview inline via `POST
//! /admin/templates/{id}/preview`. The preview bytes are wrapped in a blob
//! URL and dropped into an `<iframe>` (PDF/HTML) or offered as a download
//! link (DOCX/XLSX — browsers don't render those inline).

use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsValue;
use web_sys::{Blob, BlobPropertyBag, Url};

use crate::api::dokumen::{DocumentTemplate, PreviewBody, list_templates, preview_template};
use crate::api::error::AppError;
use crate::components::layout::{EmptyState, PageLayout, SectionCard};

const FORMATS: &[(&str, &str)] = &[
    ("pdf", "PDF"),
    ("docx", "DOCX"),
    ("html", "HTML"),
    ("xlsx", "Excel"),
];

#[component]
pub fn AdminTemplatesPage() -> impl IntoView {
    let (templates, set_templates) = signal::<Vec<DocumentTemplate>>(Vec::new());
    let (selected_id, set_selected_id) = signal::<Option<String>>(None);
    let (format, set_format) = signal("pdf".to_string());
    let (preview_url, set_preview_url) = signal::<Option<String>>(None);
    let (preview_blob_mime, set_preview_blob_mime) =
        signal::<String>("application/pdf".to_string());
    let (loading_list, set_loading_list) = signal(false);
    let (loading_preview, set_loading_preview) = signal(false);
    let (error, set_error) = signal::<Option<String>>(None);

    // Fetch the template list on mount.
    {
        Effect::new(move |_| {
            set_loading_list.set(true);
            spawn_local(async move {
                match list_templates(None, Some(true), 1, 100).await {
                    Ok(resp) => set_templates.set(resp.templates),
                    Err(e) => set_error.set(Some(format!(
                        "Daftar templat gagal dimuat: {}",
                        e.user_message()
                    ))),
                }
                set_loading_list.set(false);
            });
        });
    }

    let trigger_preview = move |template_id: String| {
        set_error.set(None);
        set_loading_preview.set(true);
        // Revoke previous blob URL — browsers leak otherwise.
        if let Some(prev) = preview_url.get_untracked() {
            let _ = Url::revoke_object_url(&prev);
        }
        set_preview_url.set(None);

        let fmt = format.get();
        let mime = mime_for(&fmt).to_string();
        set_preview_blob_mime.set(mime.clone());

        spawn_local(async move {
            match preview_template(&template_id, &fmt, &PreviewBody::default()).await {
                Ok(bytes) => match make_blob_url(&bytes, &mime) {
                    Ok(url) => set_preview_url.set(Some(url)),
                    Err(e) => set_error.set(Some(format!("Pratinjau tidak dapat dibuka: {}", e))),
                },
                Err(AppError::NotFound(msg)) => {
                    set_error.set(Some(format!("Templat tidak ditemukan: {}", msg)))
                }
                Err(e) => set_error.set(Some(format!("Pratinjau tidak dapat dibuat: {}", e))),
            }
            set_loading_preview.set(false);
        });
    };

    view! {
        <PageLayout
            title="Templat dokumen"
            description="Pratinjau templat surat, SK, dan laporan. Pilih templat, tentukan formatnya, lalu tampilkan pratinjaunya."
        >
            <Show when=move || error.get().is_some()>
                <p class="pesan pesan-bahaya" role="alert">
                    {move || error.get().unwrap_or_default()}
                </p>
            </Show>

            <div class="grid items-start gap-4 lg:grid-cols-[20rem_minmax(0,1fr)]">
                // ── Left: template list ─────────────────────────────────
                <SectionCard title="Daftar templat">
                    <Show when=move || loading_list.get()>
                        <p class="text-sm text-slate-500">"Memuat daftar…"</p>
                    </Show>
                    <Show when=move || !loading_list.get() && templates.get().is_empty()>
                        <p class="text-sm text-slate-500">"Belum ada templat"</p>
                    </Show>
                    <ul class="-mx-2 max-h-[70vh] space-y-0.5 overflow-y-auto">
                        <For
                            each=move || templates.get()
                            key=|t| t.id.clone()
                            children=move |t| {
                                let id = t.id.clone();
                                let id_for_select = id.clone();
                                let terpilih = Memo::new(move |_| {
                                    selected_id.get().as_deref() == Some(id.as_str())
                                });
                                view! {
                                    <li>
                                        <button
                                            type="button"
                                            class="w-full rounded-lg px-2 py-2 text-left text-sm transition-colors hover:bg-surface-muted"
                                            class=("bg-kuningan-tipis", move || terpilih.get())
                                            aria-pressed=move || terpilih.get().to_string()
                                            on:click=move |_| {
                                                set_selected_id.set(Some(id_for_select.clone()));
                                            }
                                        >
                                            <span class="block font-medium text-slate-50">
                                                {t.name.clone()}
                                            </span>
                                            <span class="block text-xs text-slate-500">
                                                {t.template_type.clone()} " · versi " {t.version}
                                                {if !t.is_active { " · tidak aktif" } else { "" }}
                                            </span>
                                        </button>
                                    </li>
                                }
                            }
                        />
                    </ul>
                </SectionCard>

                // ── Right: preview pane ─────────────────────────────────
                <SectionCard title="Pratinjau">
                    <div class="mb-4 flex flex-wrap items-end gap-3">
                        <div>
                            <label class="label-isian mb-1" for="format-pratinjau">
                                "Format"
                            </label>
                            <select
                                id="format-pratinjau"
                                class="isian"
                                prop:value=move || format.get()
                                on:change=move |ev| set_format.set(event_target_value(&ev))
                            >
                                {FORMATS
                                    .iter()
                                    .map(|(value, label)| {
                                        view! { <option value=*value>{*label}</option> }
                                    })
                                    .collect_view()}
                            </select>
                        </div>
                        <button
                            type="button"
                            class="tombol tombol-utama"
                            disabled=move || selected_id.get().is_none() || loading_preview.get()
                            on:click=move |_| {
                                if let Some(id) = selected_id.get() {
                                    trigger_preview(id);
                                }
                            }
                        >
                            {move || {
                                if loading_preview.get() { "Menyiapkan…" } else { "Tampilkan pratinjau" }
                            }}
                        </button>
                    </div>

                    {move || {
                        preview_url
                            .get()
                            .map(|url| {
                                let mime = preview_blob_mime.get();
                                let can_inline = mime.starts_with("application/pdf")
                                    || mime.starts_with("text/html");
                                if can_inline {
                                    view! {
                                        <iframe
                                            src=url.clone()
                                            title="Pratinjau dokumen"
                                            class="h-[75vh] w-full rounded-lg border border-garis"
                                        />
                                    }
                                        .into_any()
                                } else {
                                    // Browsers don't render .docx / .xlsx inline.
                                    view! {
                                        <div class="kotak p-6 text-center">
                                            <p class="mb-3 text-sm text-slate-400">
                                                "Format ini tidak dapat ditampilkan di peramban. Unduh berkasnya untuk melihat hasilnya."
                                            </p>
                                            <a href=url.clone() download=true class="tombol tombol-garis">
                                                "Unduh hasil"
                                            </a>
                                        </div>
                                    }
                                        .into_any()
                                }
                            })
                    }}

                    <Show when=move || selected_id.get().is_none()>
                        <EmptyState
                            title="Belum ada templat yang dipilih".to_string()
                            description="Pilih templat di daftar untuk melihat pratinjaunya.".to_string()
                        />
                    </Show>
                </SectionCard>
            </div>
        </PageLayout>
    }
}

fn mime_for(format: &str) -> &'static str {
    match format {
        "pdf" => "application/pdf",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" | "excel" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "html" => "text/html",
        _ => "application/octet-stream",
    }
}

fn make_blob_url(bytes: &[u8], mime: &str) -> Result<String, String> {
    // Wrap raw bytes in a `Uint8Array` so `Blob::new_with_u8_array_sequence_…`
    // sees them as a single chunk.
    let array = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::new();
    parts.push(&array);

    let opts = BlobPropertyBag::new();
    opts.set_type(mime);

    let blob = Blob::new_with_u8_array_sequence_and_options(&parts, &opts)
        .map_err(|e: JsValue| format!("Blob ctor: {e:?}"))?;
    Url::create_object_url_with_blob(&blob).map_err(|e: JsValue| format!("createObjectURL: {e:?}"))
}
