//! Workflow configuration admin page.
//!
//! Thin orchestrator that composes the decomposed modules under
//! [`crate::pages::workflow::config`]. Presentation and per-modal state live
//! in the submodules; this file owns routing concerns, the `Resource` that
//! feeds the list and the detail drawer, and the modal-visibility signals.

use leptos::prelude::*;
use leptos_fetch::QueryClient;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{CIRCLE, FLAG_CHECKERED, X};

use super::config::{ConfigJsonPreview, ConfigListPanel, RoleMatrix, TransitionMatrix};
use crate::api::workflow::{
    WorkflowDefinition, WorkflowDefinitionDetail, fetch_workflow_definition_detail,
    fetch_workflow_definitions, format_sla,
};
use crate::components::layout::{ErrorState, LoadingState, PageLayout, SectionCard};

/// `()`-keyed query for the workflow definitions list. Unwraps
/// `ApiResponse.data` because the wrapper isn't `Clone` (and the
/// success/message fields aren't observed by the renderer
/// anyway).
async fn query_workflow_definitions(
    _: (),
) -> Result<Vec<WorkflowDefinition>, crate::api::AppError> {
    fetch_workflow_definitions().await.map(|r| r.data)
}

/// Per-workflow detail query keyed by workflow name (`String`).
async fn query_workflow_definition_detail(
    name: String,
) -> Result<WorkflowDefinitionDetail, crate::api::AppError> {
    fetch_workflow_definition_detail(&name)
        .await
        .map(|r| r.data)
}

#[component]
pub fn WorkflowConfigManagement() -> impl IntoView {
    let client: QueryClient = expect_context();
    let list_resource = client.local_resource(query_workflow_definitions, || ());

    let (selected, set_selected) = signal::<Option<String>>(None);

    let on_view = Callback::new(move |name: String| set_selected.set(Some(name)));
    let close_detail = Callback::new(move |_| set_selected.set(None));

    view! {
        <PageLayout
            title="Konfigurasi alur kerja"
            description="Langkah, peran, transisi, dan batas waktu (SLA) tiap proses BMN"
        >
            <SectionCard title="Definisi alur kerja">
                <Suspense fallback=move || {
                    view! { <LoadingState message="Memuat daftar alur kerja…" /> }
                }>
                    {move || {
                        list_resource
                            .get()
                            .map(|result| match result {
                                Ok(workflows) => {
                                    view! {
                                        <ConfigListPanel workflows=workflows on_view=on_view />
                                    }
                                        .into_any()
                                }
                                Err(e) => {
                                    let retry: Box<dyn Fn()> = Box::new(move || {
                                        list_resource.refetch();
                                    });
                                    view! { <ErrorState error=e on_retry=retry /> }.into_any()
                                }
                            })
                    }}
                </Suspense>
            </SectionCard>

            {move || {
                selected
                    .get()
                    .map(|name| {
                        view! { <WorkflowDetailDrawer workflow_name=name on_close=close_detail /> }
                    })
            }}

        </PageLayout>
    }
}

/// Inline drawer-style panel with workflow detail: steps, transition matrix,
/// role matrix, and JSON preview. Opens from the list and hosts the step
/// editor as a nested modal.
#[component]
fn WorkflowDetailDrawer(
    workflow_name: String,
    #[prop(into)] on_close: Callback<()>,
) -> impl IntoView {
    let name_for_resource = workflow_name.clone();
    let client: QueryClient = expect_context();
    let detail_resource = client.local_resource(query_workflow_definition_detail, move || {
        name_for_resource.clone()
    });

    view! {
        <div
            class="tirai items-start sm:p-8"
            on:click=move |e| {
                if e.target() == e.current_target() {
                    on_close.run(());
                }
            }
        >
            <div class="dialog my-auto flex max-w-5xl flex-col gap-5">
                <header class="flex items-start justify-between gap-3">
                    <div>
                        <div class="text-xs font-medium text-slate-400">
                            "Detail alur kerja"
                        </div>
                        <h2 class="mt-1 text-xl font-semibold text-slate-50">{workflow_name.clone()}</h2>
                    </div>
                    <button
                        type="button"
                        class="tombol tombol-hantu tombol-ikon"
                        aria-label="Tutup"
                        on:click=move |_| on_close.run(())
                    >
                        <AppIcon icon=X />
                    </button>
                </header>

                <Suspense fallback=move || {
                    view! { <LoadingState message="Memuat detail alur kerja…" /> }
                }>
                    {move || {
                        detail_resource
                            .get()
                            .map(|result| match result {
                                Ok(detail) => {
                                    let steps = detail.steps.clone();
                                    let detail_for_json = detail.clone();
                                    let steps_for_matrix = steps.clone();
                                    let steps_for_roles = steps.clone();
                                    let step_rows = steps
                                        .into_iter()
                                        .map(|step| {
                                            let sla_label = step
                                                .sla_minutes
                                                .map(format_sla)
                                                .unwrap_or_else(|| "—".to_string());
                                            let role_label = step
                                                .required_role
                                                .as_deref()
                                                .map(lib_core::authz::role_label)
                                                .unwrap_or_else(|| "—".to_string());
                                            let next_states_label = if step.next_states.is_empty() {
                                                "Selesai di sini".to_string()
                                            } else {
                                                step.next_states.join(", ")
                                            };
                                            let is_terminal = step.is_terminal;
                                            let escalation_on = step.escalation_enabled;
                                            view! {
                                                <tr>
                                                    <td>
                                                        <div class="flex items-center gap-2">
                                                            <span class="inline-flex text-slate-500">
                                                                <AppIcon
                                                                    icon=if is_terminal { FLAG_CHECKERED } else { CIRCLE }
                                                                    size=10
                                                                />
                                                            </span>
                                                            <span class="text-sm font-medium text-slate-50">
                                                                {step.state_name.clone()}
                                                            </span>
                                                        </div>
                                                    </td>
                                                    <td>
                                                        {role_label}
                                                    </td>
                                                    <td class="tabular-nums">{sla_label}</td>
                                                    <td class="text-xs">
                                                        {next_states_label}
                                                    </td>
                                                    <td>{if escalation_on { "Ya" } else { "Tidak" }}</td>
                                                </tr>
                                            }
                                        })
                                        .collect::<Vec<_>>();

                                    view! {
                                        <div class="flex flex-col gap-5">
                                            <SectionCard
                                                title="Langkah alur kerja"
                                                dense=true
                                            >
                                                <div class="overflow-x-auto">
                                                    <table class="tabel">
                                                        <thead>
                                                            <tr>
                                                                <th>
                                                                    "Tahap"
                                                                </th>
                                                                <th>
                                                                    "Peran"
                                                                </th>
                                                                <th>
                                                                    "SLA"
                                                                </th>
                                                                <th>
                                                                    "Tahap berikutnya"
                                                                </th>
                                                                <th>
                                                                    "Eskalasi"
                                                                </th>
                                                            </tr>
                                                        </thead>
                                                        <tbody>{step_rows}</tbody>
                                                    </table>
                                                </div>
                                            </SectionCard>

                                            <SectionCard
                                                title="Matriks transisi"
                                                dense=true
                                                description="Tanda centang berarti pengajuan boleh pindah dari tahap di baris ke tahap di kolom."
                                            >
                                                <TransitionMatrix steps=steps_for_matrix />
                                            </SectionCard>

                                            <SectionCard
                                                title="Matriks peran"
                                                dense=true
                                                description="Peran yang boleh menjalankan tiap tahap."
                                            >
                                                <RoleMatrix steps=steps_for_roles />
                                            </SectionCard>

                                            <SectionCard
                                                title="Pratinjau JSON"
                                                dense=true
                                            >
                                                <ConfigJsonPreview detail=detail_for_json />
                                            </SectionCard>
                                        </div>
                                    }
                                        .into_any()
                                }
                                Err(e) => {
                                    let retry: Box<dyn Fn()> = Box::new(move || {
                                        detail_resource.refetch();
                                    });
                                    view! { <ErrorState error=e on_retry=retry /> }.into_any()
                                }
                            })
                    }}
                </Suspense>
            </div>

        </div>
    }
}
