use leptos::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatTone {
    Neutral,
    Warning,
    Danger,
}

impl StatTone {
    /// The status dot before the label. `Neutral` has none: a colour that says nothing is noise.
    fn dot_class(self) -> Option<&'static str> {
        match self {
            Self::Neutral => None,
            Self::Warning => Some("bg-warning-500"),
            Self::Danger => Some("bg-danger-500"),
        }
    }
}

/// One figure with its label and an optional caption. The number is the loudest thing in the tile;
/// a tone adds a small status dot beside the label and never colours the tile itself.
#[component]
pub fn StatCard(
    #[prop(into)] label: String,
    #[prop(into)] value: String,
    #[prop(optional, into)] caption: Option<String>,
    #[prop(default = StatTone::Neutral)] tone: StatTone,
) -> impl IntoView {
    view! {
        <div class="kartu min-w-0 p-4">
            <p class="flex items-center gap-2 text-sm text-slate-400">
                {tone
                    .dot_class()
                    .map(|c| {
                        view! {
                            <span class=format!("h-2 w-2 shrink-0 rounded-full {c}") aria-hidden="true"></span>
                        }
                    })}
                {label}
            </p>
            <p class="mt-1 break-words text-2xl font-semibold tabular-nums text-slate-50">{value}</p>
            {caption.map(|c| view! { <p class="mt-0.5 text-xs text-slate-500">{c}</p> })}
        </div>
    }
}
