//! Notifications history page
//!
//! Full page view of all user notifications: one list, the same inbox as the bell and the Perlengkapan app

use crate::components::layout::{KepalaHalaman, MainLayout};
use crate::utils::perlengkapan_access::notification_destination_allowed;
use leptos::prelude::*;
use lib_ui::components::NotificationList;

/// Notifications history page component — reads session from context
#[component]
pub fn NotificationsPage() -> impl IntoView {
    let destination_allowed = notification_destination_allowed();
    view! {
        <MainLayout>
            <KepalaHalaman
                judul="Notifikasi"
                keterangan="Pemberitahuan untuk Anda, terbaru di atas. Isinya sama dengan lonceng di Perlengkapan."
            />
            <NotificationList destination_allowed=destination_allowed />
        </MainLayout>
    }
}
