//! List of workflow definitions as cards — primary landing surface for
//! workflow admin. Owns presentation only.
//!
//! View-only: the workflows are defined in Rust and this page reports them.
//! The edit/delete/create buttons were removed together with the backend write
//! endpoints they called, which never did anything but reject the request.

use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{EYE, TREE_STRUCTURE};

use crate::api::workflow::WorkflowDefinition;

#[component]
pub fn ConfigListPanel(
    workflows: Vec<WorkflowDefinition>,
    #[prop(into)] on_view: Callback<String>,
) -> impl IntoView {
    if workflows.is_empty() {
        // Reaching this means the service returned no definitions at all —
        // the four are compiled in, so it signals a backend/transport fault
        // rather than an empty collection the operator could fill.
        return view! {
            <div class="flex flex-col items-center gap-4 rounded-xl border border-dashed border-garis bg-surface-muted py-14 text-center">
                <span class="text-3xl text-slate-500">
                    <AppIcon icon=TREE_STRUCTURE />
                </span>
                <div>
                    <h3 class="text-base font-semibold text-slate-50">"Definisi alur kerja tidak termuat"</h3>
                    <p class="mt-1 text-sm text-slate-400">
                        "Alur kerja ditetapkan di server. Daftar kosong berarti layanan sedang terganggu, bukan konfigurasi yang belum diisi."
                    </p>
                </div>
            </div>
        }
        .into_any();
    }

    let cards = workflows
        .into_iter()
        .map(|workflow| {
            let name_view = workflow.name.clone();
            let (status_class, status_label) = match workflow.status.as_str() {
                "active" => ("lencana-baik", "Aktif"),
                "draft" => ("lencana-awas", "Draft"),
                _ => ("", "Tidak aktif"),
            };
            let parallel_chip = workflow.supports_parallel_approval.then(|| {
                view! {
                    <span class="lencana lencana-baik">
                        "Persetujuan paralel"
                    </span>
                }
            });
            view! {
                <div class="kartu flex flex-col gap-4 p-5">
                    <div class="flex items-start justify-between gap-3">
                        <div>
                            <div class="flex flex-wrap items-center gap-2">
                                <h3 class="text-base font-semibold text-slate-50">
                                    {workflow.name.clone()}
                                </h3>
                                <span class=format!(
                                    "lencana {}",
                                    status_class,
                                )>
                                    <span class="h-1.5 w-1.5 rounded-full bg-current"></span>
                                    {status_label}
                                </span>
                            </div>
                            <p class="mt-2 text-sm leading-relaxed text-slate-400">
                                {workflow.description.clone()}
                            </p>
                        </div>
                    </div>
                    <div class="flex flex-wrap gap-2">
                        <span class="lencana">
                            {format!("Versi {}", workflow.version)}
                        </span>
                        {parallel_chip}
                    </div>
                    <div class="mt-auto flex gap-2">
                        <button
                            type="button"
                            class="tombol tombol-garis"
                            on:click=move |_| on_view.run(name_view.clone())
                        >
                            <AppIcon icon=EYE />
                            "Detail"
                        </button>
                    </div>
                </div>
            }
        })
        .collect::<Vec<_>>();

    view! { <div class="grid gap-4 md:grid-cols-2 xl:grid-cols-3">{cards}</div> }.into_any()
}
