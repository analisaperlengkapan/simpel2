//! Role matrix — which role owns each state, with quick summary by role.

use leptos::prelude::*;
use lib_core::authz::role_label;
use std::collections::BTreeMap;

use crate::api::workflow::WorkflowStep;

#[component]
pub fn RoleMatrix(steps: Vec<WorkflowStep>) -> impl IntoView {
    if steps.is_empty() {
        return view! {
            <p class="py-6 text-center text-sm text-slate-400">"Belum ada langkah pada alur kerja ini."</p>
        }
        .into_any();
    }

    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for step in &steps {
        let role = step
            .required_role
            .as_deref()
            .map(role_label)
            .unwrap_or_else(|| "Tanpa peran khusus".to_string());
        groups
            .entry(role)
            .or_default()
            .push(step.state_name.clone());
    }

    let rows = steps
        .into_iter()
        .map(|step| {
            let role = step
                .required_role
                .as_deref()
                .map(role_label)
                .unwrap_or_else(|| "—".to_string());
            let state_label = step.state_name.clone();
            view! {
                <tr>
                    <td class="font-medium text-slate-50">{state_label}</td>
                    <td>{role}</td>
                </tr>
            }
        })
        .collect::<Vec<_>>();

    let summary = groups
        .into_iter()
        .map(|(role, states)| {
            view! {
                <div class="min-w-0">
                    <dt>{role}</dt>
                    <dd>{format!("{} langkah: {}", states.len(), states.join(", "))}</dd>
                </div>
            }
        })
        .collect::<Vec<_>>();

    view! {
        <div class="flex flex-col gap-4">
            <div class="overflow-x-auto">
                <table class="tabel">
                    <thead>
                        <tr>
                            <th>
                                "Tahap"
                            </th>
                            <th>
                                "Peran yang diperlukan"
                            </th>
                        </tr>
                    </thead>
                    <tbody>{rows}</tbody>
                </table>
            </div>

            <div>
                <div class="mb-2 text-xs font-medium text-slate-300">"Ringkasan per peran"</div>
                <dl class="rincian lg:grid-cols-2">{summary}</dl>
            </div>
        </div>
    }
    .into_any()
}
