use leptos::prelude::*;

/// One label and its value inside `<dl class="rincian">`: the record's fields as plain text in
/// columns, not one box per field. `lebar` spans the whole row, for a paragraph (a reason, a note).
#[component]
pub fn InfoField(
    #[prop(into)] label: String,
    #[prop(into)] value: String,
    #[prop(optional)] lebar: bool,
) -> impl IntoView {
    let rentang = if lebar {
        "min-w-0 sm:col-span-full"
    } else {
        "min-w-0"
    };
    view! {
        <div class=rentang>
            <dt>{label}</dt>
            <dd>{value}</dd>
        </div>
    }
}
