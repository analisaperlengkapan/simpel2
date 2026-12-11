//! `/admin/roles` — the dynamic Otorisasi matrix.
//!
//! An administrator picks a role and checks the surfaces it may see. The
//! server stores the grants per role (V024; V027 seeds Pakaian Dinas for the
//! operational roles and every business screen for `validator_pusat`); a role
//! with no row falls back to the code default (administrators see everything,
//! everyone else nothing). The sidebar and the
//! route guard read the same answer through `GET /authz/features`.
//!
//! This replaces the old static reference page. User and role *identity*
//! administration still belongs to authenc/portal; this page only decides
//! which perlengkapan screens a role sees.

use std::collections::BTreeSet;

use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_core::authz::Feature;
use lib_ui::components::icon::AppIcon;
use lib_ui::hooks::LatestOnly;
use phosphor_leptos::{ARROW_LEFT, CHECK, FLOPPY_DISK};

use crate::api::error::AppError;
use crate::api::rbac::{
    RbacFeature, RbacMatrix, RbacRole, fetch_rbac_matrix, reset_rbac_role, update_rbac_role,
};
use crate::components::feature_access::{use_feature_refresh, use_features};
use crate::components::layout::{
    EmptyState, ErrorState, LoadingState, PageBreadcrumb, PageLayout, SectionCard,
};
use crate::routes;

const PAKAIAN_GROUP: &str = "pakaian_dinas";

fn features_of(matrix: &RbacMatrix, role: &str) -> BTreeSet<String> {
    matrix
        .roles
        .iter()
        .find(|r| r.role == role)
        .map(|r| r.features.iter().cloned().collect())
        .unwrap_or_default()
}

/// Feature catalogue grouped in display order, with the group label kept.
fn grouped_features(features: &[RbacFeature]) -> Vec<(String, String, Vec<RbacFeature>)> {
    let mut groups: Vec<(String, String, Vec<RbacFeature>)> = Vec::new();
    for feature in features {
        if let Some((_, _, items)) = groups.iter_mut().find(|(key, _, _)| *key == feature.group) {
            items.push(feature.clone());
        } else {
            groups.push((
                feature.group.clone(),
                feature.group_label.clone(),
                vec![feature.clone()],
            ));
        }
    }
    groups
}

fn konfirmasi_buang_draf() -> bool {
    web_sys::window()
        .and_then(|w| {
            w.confirm_with_message(
                "Ada perubahan otorisasi yang belum disimpan. Buang perubahan itu dan pindah role?",
            )
            .ok()
        })
        .unwrap_or(false)
}

#[component]
pub fn AdminRolesPage() -> impl IntoView {
    let (matrix, set_matrix) = signal::<Option<RbacMatrix>>(None);
    let (loading, set_loading) = signal(true);
    let (load_error, set_load_error) = signal::<Option<AppError>>(None);
    let (reload_tick, set_reload_tick) = signal(0_u32);
    let (selected, set_selected) = signal::<Option<String>>(None);
    let (draft, set_draft) = signal::<BTreeSet<String>>(BTreeSet::new());
    let (saving, set_saving) = signal(false);
    let (notice, set_notice) = signal::<Option<String>>(None);
    let (action_error, set_action_error) = signal::<Option<String>>(None);
    let latest = LatestOnly::new();
    let features = use_features();
    let refresh_features = use_feature_refresh();

    Effect::new(move |_| {
        let _ = reload_tick.get();
        set_loading.set(true);
        set_load_error.set(None);
        let ticket = latest.ticket();
        spawn_local(async move {
            let result = fetch_rbac_matrix().await;
            if !latest.is_current(ticket) {
                return;
            }
            match result {
                Ok(m) => {
                    let chosen = selected
                        .get_untracked()
                        .filter(|role| m.roles.iter().any(|r| r.role == *role))
                        .or_else(|| m.roles.first().map(|r| r.role.clone()));
                    if let Some(role) = chosen {
                        let features = features_of(&m, &role);
                        set_selected.set(Some(role));
                        set_draft.set(features);
                    }
                    set_matrix.set(Some(m));
                }
                Err(e) => set_load_error.set(Some(e)),
            }
            set_loading.set(false);
        });
    });

    let selected_role = Memo::new(move |_| {
        let role = selected.get()?;
        let matrix = matrix.get()?;
        matrix.roles.into_iter().find(|r| r.role == role)
    });

    let dirty = Memo::new(move |_| {
        let Some(role) = selected_role.get() else {
            return false;
        };
        let saved: BTreeSet<String> = role.features.into_iter().collect();
        saved != draft.get()
    });

    let can_reset = Memo::new(move |_| selected_role.get().is_some_and(|r| r.configured));

    let select_role = move |role: String| {
        if saving.get_untracked() || selected.get_untracked().as_deref() == Some(role.as_str()) {
            return;
        }
        if dirty.get_untracked() && !konfirmasi_buang_draf() {
            return;
        }
        if let Some(matrix) = matrix.get_untracked() {
            let features = features_of(&matrix, &role);
            set_selected.set(Some(role));
            set_draft.set(features);
            set_notice.set(None);
            set_action_error.set(None);
        }
    };

    let apply_preset = move |only_pakaian: bool| {
        if saving.get_untracked() {
            return;
        }
        let Some(role) = selected_role.get_untracked() else {
            return;
        };
        let Some(matrix) = matrix.get_untracked() else {
            return;
        };
        let set: BTreeSet<String> = matrix
            .features
            .iter()
            .filter(|feature| role.is_admin || !feature.admin_only)
            .filter(|feature| !only_pakaian || feature.group == PAKAIAN_GROUP)
            .map(|feature| feature.key.clone())
            .collect();
        set_draft.set(set);
    };

    let refresh_after_save = refresh_features;
    let refresh_after_reset = refresh_features;

    let save = move |_: ()| {
        if saving.get_untracked() {
            return;
        }
        let Some(role) = selected_role.get_untracked() else {
            return;
        };
        let expected_revision = role.revision;
        let role_for_request = role.role;
        let features: Vec<String> = draft.get_untracked().into_iter().collect();
        let refresh = refresh_after_save;
        set_saving.set(true);
        set_notice.set(None);
        set_action_error.set(None);
        spawn_local(async move {
            match update_rbac_role(&role_for_request, features, expected_revision).await {
                Ok(m) => {
                    let saved = features_of(&m, &role_for_request);
                    set_matrix.set(Some(m));
                    if selected.get_untracked().as_deref() == Some(role_for_request.as_str()) {
                        set_draft.set(saved);
                    }
                    set_notice.set(Some(format!(
                        "Otorisasi role '{}' disimpan.",
                        role_for_request
                    )));
                    if let Some(refresh) = refresh {
                        refresh.refresh();
                    }
                }
                Err(AppError::Conflict(_)) => {
                    set_action_error.set(Some(
                        "Otorisasi role ini sudah diubah administrator lain. Matriks dimuat ulang; periksa perubahan terbaru."
                            .to_string(),
                    ));
                    set_matrix.set(None);
                    set_loading.set(true);
                    set_reload_tick.update(|t| *t = t.wrapping_add(1));
                }
                Err(e) => set_action_error.set(Some(e.user_message())),
            }
            set_saving.set(false);
        });
    };

    let reset = move |_: ()| {
        if saving.get_untracked() {
            return;
        }
        let Some(role) = selected_role.get_untracked() else {
            return;
        };
        let expected_revision = role.revision;
        let role_for_request = role.role;
        let refresh = refresh_after_reset;
        set_saving.set(true);
        set_notice.set(None);
        set_action_error.set(None);
        spawn_local(async move {
            match reset_rbac_role(&role_for_request, expected_revision).await {
                Ok(m) => {
                    let restored = features_of(&m, &role_for_request);
                    set_matrix.set(Some(m));
                    if selected.get_untracked().as_deref() == Some(role_for_request.as_str()) {
                        set_draft.set(restored);
                    }
                    set_notice.set(Some(format!(
                        "Role '{}' kembali ke bawaan.",
                        role_for_request
                    )));
                    if let Some(refresh) = refresh {
                        refresh.refresh();
                    }
                }
                Err(AppError::Conflict(_)) => {
                    set_action_error.set(Some(
                        "Otorisasi role ini sudah diubah administrator lain. Matriks dimuat ulang; periksa perubahan terbaru."
                            .to_string(),
                    ));
                    set_matrix.set(None);
                    set_loading.set(true);
                    set_reload_tick.update(|t| *t = t.wrapping_add(1));
                }
                Err(e) => set_action_error.set(Some(e.user_message())),
            }
            set_saving.set(false);
        });
    };

    let breadcrumbs = vec![
        PageBreadcrumb::new("Dashboard", routes::path::DASHBOARD),
        PageBreadcrumb::new("Admin", routes::path::ADMIN_ROLES),
        PageBreadcrumb::leaf("Otorisasi"),
    ];

    view! {
        <PageLayout
            title="Otorisasi"
            description="Atur menu dan fitur yang tampil untuk setiap role. Perubahan berlaku pada pemuatan halaman berikutnya; data tetap dilindungi oleh aturan akses di server."
            icon="fas fa-user-shield"
            breadcrumbs=breadcrumbs
        >
            <Show when=move || !features.get().contains(Feature::AdminOtorisasi)>
                <div class="mb-4 rounded-lg border border-warning-500/30 bg-warning-500/10 px-3 py-2 text-sm text-warning-200">
                    "Fitur Otorisasi tidak dicentang untuk role Anda. Halaman ini tetap dibuka sebagai jalur pemulihan; centang Otorisasi untuk role yang berwenang agar menu ini tampil kembali."
                </div>
            </Show>
            {move || {
                if loading.get() && matrix.get().is_none() {
                    return view! {
                        <LoadingState message="Memuat matriks otorisasi..." />
                    }
                        .into_any();
                }
                if let Some(error) = load_error.get() {
                    let retry: Box<dyn Fn()> = Box::new(move || {
                        set_reload_tick.update(|t| *t += 1);
                    });
                    return view! { <ErrorState error=error on_retry=retry /> }.into_any();
                }
                let Some(matrix) = matrix.get() else {
                    return view! {
                        <EmptyState
                            title="Matriks belum tersedia"
                            description="Server belum mengembalikan daftar role dan fitur."
                            icon="fas fa-user-shield"
                        />
                    }
                        .into_any();
                };
                let groups = grouped_features(&matrix.features);
                view! {
                    <div class="grid gap-6 xl:grid-cols-[18rem_minmax(0,1fr)]">
                        <SectionCard title="Role" icon="fas fa-users" dense=true>
                            <div class="space-y-1">
                                {matrix
                                    .roles
                                    .into_iter()
                                    .map(|role| {
                                        let role_key = role.role.clone();
                                        let role_key_for_class = role.role.clone();
                                        let selected_now = move || {
                                            selected.get().as_deref() == Some(role_key_for_class.as_str())
                                        };
                                        view! {
                                            <button
                                                type="button"
                                                on:click=move |_| select_role(role_key.clone())
                                                disabled=move || saving.get()
                                                class=move || {
                                                    let base = "w-full rounded-lg border px-3 py-2.5 text-left transition disabled:cursor-not-allowed disabled:opacity-60";
                                                    if selected_now() {
                                                        format!(
                                                            "{base} border-gold-500/40 bg-gold-500/10 text-slate-50",
                                                        )
                                                    } else {
                                                        format!(
                                                            "{base} border-transparent text-slate-300 hover:border-tinta/10 hover:bg-tinta/[0.04]",
                                                        )
                                                    }
                                                }
                                            >
                                                <span class="flex items-center justify-between gap-2">
                                                    <span class="text-sm font-medium">{role.label}</span>
                                                    {role
                                                        .is_admin
                                                        .then(|| {
                                                            view! {
                                                                <span class="rounded border border-danger-500/30 bg-danger-500/10 px-1.5 py-0.5 text-[0.65rem] font-semibold text-danger-300">
                                                                    "Admin"
                                                                </span>
                                                            }
                                                        })}
                                                </span>
                                                <span class="mt-1 block text-xs leading-relaxed text-slate-500">
                                                    {role.description}
                                                </span>
                                                <span class="mt-1.5 flex items-center gap-2 text-[0.7rem] text-slate-500">
                                                    <span>
                                                        {if role.configured { "Diatur" } else { "Tanpa pengaturan" }}
                                                    </span>
                                                    <span aria-hidden="true">"·"</span>
                                                    <span>{format!("{} fitur", role.features.len())}</span>
                                                </span>
                                            </button>
                                        }
                                    })
                                    .collect_view()}
                            </div>
                        </SectionCard>

                        <SectionCard
                            title="Fitur dan menu"
                            description="Centang permukaan yang boleh dibuka role ini. Halaman admin tetap hanya untuk administrator."
                            icon="fas fa-sliders-h"
                        >
                            {move || {
                                let Some(role) = selected_role.get() else {
                                    return view! {
                                        <EmptyState
                                            title="Pilih role"
                                            description="Pilih role di sebelah kiri untuk mengatur fiturnya."
                                            icon="fas fa-user-tag"
                                        />
                                    }
                                        .into_any();
                                };
                                view! {
                                    <RoleEditor
                                        role=role
                                        groups=groups.clone()
                                        draft=draft
                                        set_draft=set_draft
                                        saving=saving
                                        dirty=dirty
                                        can_reset=can_reset
                                        notice=notice
                                        action_error=action_error
                                        on_all=Callback::new(move |_| apply_preset(false))
                                        on_pakaian=Callback::new(move |_| apply_preset(true))
                                        on_save=Callback::new(save)
                                        on_reset=Callback::new(reset)
                                    />
                                }
                                    .into_any()
                            }}
                        </SectionCard>
                    </div>
                }
                    .into_any()
            }}
        </PageLayout>
    }
}

#[component]
fn RoleEditor(
    role: RbacRole,
    groups: Vec<(String, String, Vec<RbacFeature>)>,
    draft: ReadSignal<BTreeSet<String>>,
    set_draft: WriteSignal<BTreeSet<String>>,
    saving: ReadSignal<bool>,
    dirty: Memo<bool>,
    can_reset: Memo<bool>,
    notice: ReadSignal<Option<String>>,
    action_error: ReadSignal<Option<String>>,
    on_all: Callback<()>,
    on_pakaian: Callback<()>,
    on_save: Callback<()>,
    on_reset: Callback<()>,
) -> impl IntoView {
    let role_label = role.label.clone();
    let role_description = role.description.clone();
    let is_admin = role.is_admin;
    let configured = role.configured;
    let save_disabled = Memo::new(move |_| saving.get() || !dirty.get());
    let reset_disabled = Memo::new(move |_| saving.get() || !can_reset.get());

    view! {
        <div class="space-y-5">
            <div class="flex flex-col gap-3 border-b border-tinta/[0.06] pb-4 sm:flex-row sm:items-start sm:justify-between">
                <div>
                    <div class="flex flex-wrap items-center gap-2">
                        <h3 class="text-base font-semibold text-slate-50">{role_label}</h3>
                        {is_admin
                            .then(|| {
                                view! {
                                    <span class="rounded border border-danger-500/30 bg-danger-500/10 px-1.5 py-0.5 text-[0.65rem] font-semibold text-danger-300">
                                        "Administrator"
                                    </span>
                                }
                            })}
                        <span class="rounded border border-tinta/10 bg-tinta/[0.04] px-1.5 py-0.5 text-[0.65rem] text-slate-400">
                            {if configured { "Diatur" } else { "Tanpa pengaturan" }}
                        </span>
                    </div>
                    <p class="mt-1 text-sm text-slate-400">{role_description}</p>
                </div>
                <div class="flex flex-wrap items-center gap-2">
                    <button
                        type="button"
                        on:click=move |_| on_all.run(())
                        disabled=move || saving.get()
                        class="focus-ring rounded-lg border border-tinta/[0.08] bg-tinta/[0.04] px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-tinta/[0.08] disabled:cursor-not-allowed disabled:opacity-50"
                    >
                        "Semua fitur"
                    </button>
                    <button
                        type="button"
                        on:click=move |_| on_pakaian.run(())
                        disabled=move || saving.get()
                        class="focus-ring rounded-lg border border-tinta/[0.08] bg-tinta/[0.04] px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-tinta/[0.08] disabled:cursor-not-allowed disabled:opacity-50"
                    >
                        "Hanya Pakaian Dinas"
                    </button>
                    <button
                        type="button"
                        on:click=move |_| on_reset.run(())
                        disabled=move || reset_disabled.get()
                        title="Hapus pengaturan role ini: administrator kembali melihat semua fitur, role lain tidak melihat menu apa pun"
                        class="focus-ring rounded-lg border border-tinta/[0.08] bg-tinta/[0.04] px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-tinta/[0.08] disabled:cursor-not-allowed disabled:opacity-50"
                    >
                        <AppIcon icon=ARROW_LEFT size=12 />
                        <span class="ml-1.5">"Kembalikan ke bawaan"</span>
                    </button>
                </div>
            </div>

            {move || {
                notice
                    .get()
                    .map(|message| {
                        view! {
                            <div class="rounded-lg border border-success-500/30 bg-success-500/10 px-3 py-2 text-sm text-success-300">
                                <AppIcon icon=CHECK size=14 />
                                <span class="ml-1.5">{message}</span>
                            </div>
                        }
                    })
            }}
            {move || {
                action_error
                    .get()
                    .map(|message| {
                        view! {
                            <div class="rounded-lg border border-danger-500/30 bg-danger-500/10 px-3 py-2 text-sm text-danger-300">
                                {message}
                            </div>
                        }
                    })
            }}

            <div class="space-y-5">
                {groups
                    .into_iter()
                    .map(|(key, label, features)| {
                        let feature_count = features.len();
                        view! {
                            <section data-group=key>
                                <h4 class="mb-2 flex items-center gap-2 text-xs font-semibold text-slate-300">
                                    <AppIcon icon=CHECK size=12 />
                                    <span>{label}</span>
                                    <span class="text-slate-600">{format!("({feature_count})")}</span>
                                </h4>
                                <div class="grid gap-2 sm:grid-cols-2">
                                    {features
                                        .into_iter()
                                        .map(|feature| {
                                            let disabled = feature.admin_only && !is_admin;
                                            let key = feature.key.clone();
                                            let key_for_checked = key.clone();
                                            let key_for_change = key.clone();
                                            let label = feature.label.clone();
                                            let admin_only = feature.admin_only;
                                            let base = "flex items-start gap-2.5 rounded-lg border border-tinta/[0.06] bg-tinta/[0.02] px-3 py-2";
                                            let class = if disabled {
                                                format!("{base} opacity-45")
                                            } else {
                                                base.to_string()
                                            };
                                            view! {
                                                <label class=class>
                                                    <input
                                                        type="checkbox"
                                                        class="mt-0.5 h-4 w-4 cursor-pointer accent-gold-400"
                                                        prop:checked=move || draft.get().contains(&key_for_checked)
                                                        disabled=move || disabled || saving.get()
                                                        on:change=move |ev| {
                                                            let checked = event_target_checked(&ev);
                                                            set_draft
                                                                .update(|set| {
                                                                    if checked {
                                                                        set.insert(key_for_change.clone());
                                                                    } else {
                                                                        set.remove(&key_for_change);
                                                                    }
                                                                });
                                                        }
                                                    />
                                                    <span class="min-w-0">
                                                        <span class="block text-sm text-slate-200">{label}</span>
                                                        {admin_only
                                                            .then(|| {
                                                                view! {
                                                                    <span class="mt-0.5 block text-[0.7rem] text-slate-500">
                                                                        "Halaman administrator"
                                                                    </span>
                                                                }
                                                            })}
                                                    </span>
                                                </label>
                                            }
                                        })
                                        .collect_view()}
                                </div>
                            </section>
                        }
                    })
                    .collect_view()}
            </div>

            <div class="flex flex-col gap-2 border-t border-tinta/[0.06] pt-4 sm:flex-row sm:items-center sm:justify-between">
                <p class="text-xs text-slate-500">
                    {move || {
                        if dirty.get() { "Ada perubahan yang belum disimpan." } else { "Tidak ada perubahan." }
                    }}
                </p>
                <button
                    type="button"
                    on:click=move |_| on_save.run(())
                    disabled=move || save_disabled.get()
                    class="focus-ring inline-flex items-center justify-center rounded-lg bg-gold-gradient px-4 py-2 text-sm font-semibold text-navy-950 shadow-sm transition hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-50"
                >
                    <AppIcon icon=FLOPPY_DISK size=14 />
                    <span class="ml-1.5">{move || if saving.get() { "Menyimpan..." } else { "Simpan" }}</span>
                </button>
            </div>
        </div>
    }
}
