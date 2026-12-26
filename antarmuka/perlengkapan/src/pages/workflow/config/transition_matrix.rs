//! Transition matrix — visual grid of allowed transitions: from-state × to-state.

use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{CHECK, CIRCLE, FLAG_CHECKERED};

use crate::api::workflow::WorkflowStep;

#[component]
pub fn TransitionMatrix(steps: Vec<WorkflowStep>) -> impl IntoView {
    let state_names: Vec<String> = steps.iter().map(|s| s.state_name.clone()).collect();
    if state_names.is_empty() {
        return view! {
            <p class="py-6 text-center text-sm text-slate-400">"Belum ada langkah pada alur kerja ini."</p>
        }
        .into_any();
    }

    let header_cells = state_names
        .iter()
        .map(|name| {
            view! {
                <th>
                    {name.clone()}
                </th>
            }
        })
        .collect::<Vec<_>>();

    let state_names_for_rows = state_names.clone();
    let rows = steps
        .into_iter()
        .map(|step| {
            let row_label = step.state_name.clone();
            let is_terminal = step.is_terminal;
            let next_states = step.next_states.clone();
            let cells = state_names_for_rows
                .iter()
                .map(|target| {
                    let allowed = next_states.iter().any(|n| n == target);
                    view! {
                        <td class="text-center">
                            {allowed
                                .then(|| {
                                    view! {
                                        <span class="inline-flex text-slate-50" title="Boleh">
                                            <AppIcon icon=CHECK />
                                        </span>
                                    }
                                })}
                        </td>
                    }
                })
                .collect::<Vec<_>>();
            view! {
                <tr>
                    <th>
                        <div class="flex items-center gap-2">
                            <span class="inline-flex text-slate-500">
                                <AppIcon
                                    icon=if is_terminal { FLAG_CHECKERED } else { CIRCLE }
                                    size=10
                                />
                            </span>
                            {row_label}
                        </div>
                    </th>
                    {cells}
                </tr>
            }
        })
        .collect::<Vec<_>>();

    view! {
        <div class="overflow-x-auto">
            <table class="tabel">
                <thead>
                    <tr>
                        <th>
                            "Dari tahap"
                        </th>
                        {header_cells}
                    </tr>
                </thead>
                <tbody>{rows}</tbody>
            </table>
        </div>
    }
    .into_any()
}
