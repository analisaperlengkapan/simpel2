//! Real-time Validation Feedback Components
//!
//! Provides immediate feedback on CAPTCHA validation attempts

use super::types::*;
use crate::components::forms::Button;
use crate::core::types::{ButtonSize, ButtonVariant};
use leptos::prelude::*;

/// Validation status for real-time feedback
#[derive(Debug, Clone, PartialEq)]
pub enum ValidationStatus {
    Idle,
    Validating,
    Success,
    Failed(String),
    RateLimited(u32), // seconds until retry
}

/// Progressive difficulty indicator component
#[component]
pub fn DifficultyIndicator(
    current_difficulty: u8,
    max_difficulty: u8,
    attempts: u32,
    max_attempts: u32,
) -> impl IntoView {
    let difficulty_percentage = (current_difficulty as f32 / max_difficulty as f32 * 100.0) as u32;
    let _attempts_percentage = (attempts as f32 / max_attempts as f32 * 100.0) as u32;

    view! {
        <div class="difficulty-indicator bg-surface-muted border border-garis rounded-lg p-3 mb-4">
            <div class="flex items-center justify-between mb-2">
                <span class="text-sm font-medium text-slate-200">
                    "Challenge Difficulty"
                </span>
                <span class="text-xs text-slate-400">
                    "Level " {current_difficulty} "/" {max_difficulty}
                </span>
            </div>

            <div class="difficulty-bar bg-tinta/10 rounded-full h-2 mb-3">
                <div
                    class=move || {
                        format!(
                            "h-2 rounded-full transition-all duration-500 {}",
                            match current_difficulty {
                                1..=3 => "bg-success-500",
                                4..=6 => "bg-warning-500",
                                7..=8 => "bg-warning-500",
                                _ => "bg-danger-500",
                            },
                        )
                    }
                    style=move || format!("width: {}%", difficulty_percentage)
                ></div>
            </div>

            <div class="flex items-center justify-between text-xs">
                <div class="flex items-center space-x-2">
                    <span class="text-slate-300">"Attempts:"</span>
                    <div class="flex space-x-1">
                        {(0..max_attempts)
                            .map(|i| {
                                view! {
                                    <div class=format!(
                                        "w-2 h-2 rounded-full {}",
                                        if i < attempts {
                                            "bg-danger-500"
                                        } else {
                                            "bg-tinta/10"
                                        },
                                    )></div>
                                }
                            })
                            .collect::<Vec<_>>()}
                    </div>
                </div>

                <span class=move || {
                    format!(
                        "font-medium {}",
                        match current_difficulty {
                            1..=3 => "text-success-400",
                            4..=6 => "text-warning-400",
                            7..=8 => "text-warning-400",
                            _ => "text-danger-400",
                        },
                    )
                }>
                    {match current_difficulty {
                        1..=3 => "Easy",
                        4..=6 => "Medium",
                        7..=8 => "Hard",
                        _ => "Expert",
                    }}
                </span>
            </div>
        </div>
    }
}

/// Real-time validation status component
#[component]
pub fn ValidationStatusIndicator(
    status: ReadSignal<ValidationStatus>,
    on_retry: Option<Callback<()>>,
) -> impl IntoView {
    view! {
        <div class="validation-status">
            {move || {
                match status.get() {
                    ValidationStatus::Idle => ().into_any(),
                    ValidationStatus::Validating => {
                        view! {
                            <p class="pesan pesan-info mb-3" role="status">
                                "Memeriksa jawaban…"
                            </p>
                        }
                            .into_any()
                    }
                    ValidationStatus::Success => {
                        view! {
                            <p class="pesan pesan-baik mb-3" role="status">
                                "Verifikasi berhasil"
                            </p>
                        }
                            .into_any()
                    }
                    ValidationStatus::Failed(message) => {
                        view! {
                            <div class="pesan pesan-bahaya mb-3" role="alert">
                                <p class="font-medium">"Verifikasi gagal"</p>
                                <p>{message}</p>
                                {on_retry
                                    .map(|ulangi| {
                                        view! {
                                            <button
                                                type="button"
                                                class="tombol tombol-garis tombol-kecil mt-2"
                                                on:click=move |_| ulangi.run(())
                                            >
                                                "Coba lagi"
                                            </button>
                                        }
                                    })}
                            </div>
                        }
                            .into_any()
                    }
                    ValidationStatus::RateLimited(seconds) => {
                        view! {
                            <p class="pesan pesan-awas mb-3" role="status">
                                "Terlalu banyak percobaan. Tunggu " {seconds}
                                " detik sebelum mencoba lagi."
                            </p>
                        }
                            .into_any()
                    }
                }
            }}
        </div>
    }
}

/// Input validation feedback component
#[component]
pub fn InputValidationFeedback(
    input_value: ReadSignal<String>,
    challenge_type: ChallengeType,
    is_validating: bool,
) -> impl IntoView {
    // Real-time input validation
    let validation_state = move || {
        let value = input_value.get();
        let trimmed_value = value.trim();

        if trimmed_value.is_empty() {
            return ("idle", "Enter your answer", "text-slate-400");
        }

        match challenge_type {
            ChallengeType::Visual | ChallengeType::Logical => {
                if value.chars().all(|c| c.is_ascii_digit()) {
                    ("valid", "Looks good!", "text-success-400")
                } else {
                    ("warning", "Expected a number", "text-warning-400")
                }
            }
            ChallengeType::Audio => {
                if value.len() >= 2 {
                    ("valid", "Answer received", "text-success-400")
                } else {
                    ("partial", "Keep typing…", "text-info-400")
                }
            }
            _ => {
                if !value.is_empty() {
                    ("valid", "Answer received", "text-success-400")
                } else {
                    ("idle", "Enter your answer", "text-slate-400")
                }
            }
        }
    };

    view! {
        <div class="input-feedback mt-1">
            {move || {
                let (state, message, color_class) = validation_state();

                view! {
                    <div class=format!("flex items-center space-x-2 text-xs {}", color_class)>
                        <span class=format!(
                            "w-2 h-2 rounded-full {}",
                            match state {
                                "valid" => "bg-success-500",
                                "warning" => "bg-warning-500",
                                "partial" => "bg-info-500 animate-pulse",
                                _ => "bg-tinta/10",
                            },
                        )></span>
                        <span>{message}</span>
                        {if is_validating {
                            view! {
                                <div class="animate-spin rounded-full h-3 w-3 border border-garis-kuat border-t-transparent"></div>
                            }
                                .into_any()
                        } else {
                            ().into_any()
                        }}
                    </div>
                }
            }}
        </div>
    }
}

/// Progress indicator for multi-step challenges
#[component]
pub fn ChallengeProgressIndicator(
    current_step: u8,
    total_steps: u8,
    step_names: Vec<String>,
) -> impl IntoView {
    view! {
        <div class="challenge-progress mb-4">
            <div class="flex items-center justify-between mb-2">
                <span class="text-sm font-medium text-slate-200">
                    "Challenge Progress"
                </span>
                <span class="text-xs text-slate-400">
                    "Step " {current_step} " of " {total_steps}
                </span>
            </div>

            <div class="flex items-center space-x-2">
                {(1..=total_steps)
                    .map(|step| {
                        let is_current = step == current_step;
                        let is_completed = step < current_step;
                        let _step_name = step_names
                            .get((step - 1) as usize)
                            .cloned()
                            .unwrap_or_else(|| format!("Step {}", step));

                        view! {
                            <div class="flex items-center">
                                <div class=format!(
                                    "w-8 h-8 rounded-full flex items-center justify-center text-xs font-medium transition-colors {}",
                                    if is_completed {
                                        "lencana-baik"
                                    } else if is_current {
                                        "lencana-info"
                                    } else {
                                        ""
                                    },
                                )>
                                    {if is_completed {
                                        "✓".to_string()
                                    } else {
                                        format!("{}", step)
                                    }}
                                </div>

                                {if step < total_steps {
                                    view! {
                                        <div class=format!(
                                            "w-8 h-0.5 mx-1 {}",
                                            if is_completed {
                                                "bg-success-500"
                                            } else {
                                                "bg-tinta/10"
                                            },
                                        )></div>
                                    }
                                        .into_any()
                                } else {
                                    ().into_any()
                                }}
                            </div>
                        }
                    })
                    .collect::<Vec<_>>()}
            </div>

            <div class="mt-2 text-xs text-slate-300 text-center">
                {step_names
                    .get((current_step - 1) as usize)
                    .cloned()
                    .unwrap_or_else(|| format!("Step {}", current_step))}
            </div>
        </div>
    }
}

/// Retry mechanism component
#[component]
pub fn RetryMechanism(
    attempts_remaining: u8,
    _max_attempts: u8,
    cooldown_seconds: Option<u32>,
    _on_retry: Callback<()>,
    _on_new_challenge: Callback<()>,
) -> impl IntoView {
    let (countdown, set_countdown) = signal(cooldown_seconds.unwrap_or(0));

    // Countdown effect
    Effect::new(move |_| {
        if let Some(initial_seconds) = cooldown_seconds {
            set_countdown.set(initial_seconds);

            let _interval_handle = gloo_timers::callback::Interval::new(1000, move || {
                set_countdown.update(|count| {
                    if *count > 0 {
                        *count -= 1;
                    }
                });
            });

            // on_cleanup(move || {
            //     drop(interval_handle);
            // });
        }
    });

    view! {
        <div class="retry-mechanism bg-surface-muted border border-garis rounded-lg p-4">
            <div class="text-center">
                <div class="text-sm font-medium text-slate-50 mb-2">
                    {if attempts_remaining > 0 {
                        format!(
                            "You have {} attempt{} remaining",
                            attempts_remaining,
                            if attempts_remaining == 1 { "" } else { "s" },
                        )
                    } else {
                        "No attempts remaining".to_string()
                    }}
                </div>

                {if countdown.get() > 0 {
                    view! {
                        <div class="text-xs text-slate-300 mb-3">
                            "Please wait " {countdown.get()} " seconds before retrying"
                        </div>
                    }
                        .into_any()
                } else {
                    ().into_any()
                }}

                <div class="flex justify-center space-x-2">
                    {if attempts_remaining > 0 && countdown.get() == 0 {
                        view! {
                            <Button
                                // on_click=Some(Box::new(move || on_retry(())))
                                variant=ButtonVariant::Primary
                                size=ButtonSize::Small
                            >
                                "Retry Challenge"
                            </Button>
                        }
                            .into_any()
                    } else {
                        ().into_any()
                    }}
                    <Button
                        // on_click=Some(Box::new(move || on_new_challenge(())))
                        variant=ButtonVariant::Secondary
                        size=ButtonSize::Small
                        disabled=countdown.get() != 0
                    >
                        "New Challenge"
                    </Button>
                </div>
            </div>
        </div>
    }
}
