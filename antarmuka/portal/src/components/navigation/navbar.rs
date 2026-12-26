//! Main navigation bar component
//!
//! The same header as Perlengkapan: a panel-coloured bar, 56 px tall, with the brass line on top.
//! Brand, search, notifications, the signed-in user, and the way out. Below `lg` the menu opens as a
//! drawer; from `lg` it is the sidebar.

use crate::components::navigation::menu::resolve_menu_sections;
use crate::components::navigation::sidebar::DaftarMenu;
use crate::features::auth::{AuthService, UserSession};
use crate::features::profile::page::PegawaiAvatar;
use crate::routes;
use crate::utils::perlengkapan_access::notification_destination_allowed;
use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use lib_ui::components::{AvatarSize, GlobalSearchBar, NotificationBell};
use phosphor_leptos::{LIST, SIGN_OUT, X};

/// Main navigation bar
#[component]
pub fn Navbar(
    /// Optional user session.
    ///
    /// Accepts a raw `Option<UserSession>` because legacy call-sites
    /// pass through a context-derived `Option`. Defaults to `None`
    /// when omitted thanks to the explicit `default` attribute.
    #[prop(default = None)]
    user_session: Option<UserSession>,
    /// Logout callback. Same `Option` rationale as `user_session`.
    #[prop(default = None)]
    on_logout: Option<Box<dyn Fn()>>,
) -> impl IntoView {
    use std::rc::Rc;
    let keluar = Rc::new(move || match on_logout.as_ref() {
        Some(callback) => callback(),
        None => AuthService::logout(),
    });
    let keluar_di_laci = Rc::clone(&keluar);
    let (mobile_open, set_mobile_open) = signal(false);
    // Drawer mobile menutupi layar sempit: tutup setiap rute berubah, apa pun cara navigasinya
    // (tautan menu, tombol kembali, tautan di isi halaman), bukan hanya saat butir menu diklik.
    let location_path = leptos_router::hooks::use_location().pathname;
    Effect::new(move |_| {
        let _ = location_path.get();
        set_mobile_open.set(false);
    });
    let menu_sections = resolve_menu_sections(user_session.as_ref());
    let destination_allowed = notification_destination_allowed();
    let masuk = user_session.is_some();

    // Tata letak header: tingginya tetap 56 px, jadi isinya TIDAK BOLEH membungkus. Kontainernya selebar
    // halaman (bukan `container`, yang menyempit ke 1024 px di bawah 1280 px dan menjepit judul,
    // pencarian, dan kartu pengguna ke dalam satu baris sehingga judul dan nama terbungkus tiga baris dan
    // meluap). Dari `xl` nama, peran, dan label "Keluar" tampil; di bawahnya avatar dan ikon saja (nama ada di
    // tooltip), dan teks selalu `whitespace-nowrap`/`truncate`.
    view! {
        <nav
            class="sticky top-0 z-50 border-b border-t-2 border-b-garis border-t-kuningan bg-surface-panel"
            role="navigation"
            aria-label="Navigasi utama"
        >
            <div class="flex h-14 items-center gap-3 px-3 sm:px-4">
                // Brand
                <div class="flex shrink-0 items-center gap-1 sm:gap-2">
                    <button
                        type="button"
                        on:click=move |_| set_mobile_open.update(|v| *v = !*v)
                        class="tombol tombol-hantu tombol-ikon lg:hidden"
                        aria-label="Buka menu navigasi"
                        aria-controls="laci-menu"
                        aria-expanded=move || mobile_open.get().to_string()
                    >
                        {move || {
                            if mobile_open.get() {
                                view! { <AppIcon icon=X /> }
                            } else {
                                view! { <AppIcon icon=LIST /> }
                            }
                        }}
                    </button>
                    // Logo SIMPEL v2 yang sama dengan header Perlengkapan, satu berkas per tema, dan kata
                    // "Portal". Berkas tetap, bukan alamat yang bisa diisi: logo dari alamat yang salah dulu
                    // jatuh menjadi huruf "K" di bilah ini.
                    <a
                        href="/portal"
                        class="flex items-center gap-3 rounded-md no-underline"
                        data-testid="logo-portal"
                    >
                        <img
                            src="/portal/assets/simpel-logo-kecil-terang.png"
                            alt="SIMPEL v2"
                            data-testid="logo-gambar"
                            class="block h-9 w-auto dark:hidden"
                        />
                        <img
                            src="/portal/assets/simpel-logo-kecil.png"
                            alt="SIMPEL v2"
                            data-testid="logo-gambar-gelap"
                            class="hidden h-9 w-auto dark:block"
                        />
                        <span
                            data-testid="nama-aplikasi"
                            class="hidden whitespace-nowrap border-l border-garis pl-3 text-sm font-medium text-slate-300 md:block"
                        >
                            "Portal"
                        </span>
                    </a>
                </div>

                <div class="flex min-w-0 flex-1 justify-center">
                    {masuk
                        .then(|| {
                            view! {
                                <GlobalSearchBar class="hidden w-full max-w-md lg:block".to_string() />
                            }
                        })}
                </div>

                <div class="flex shrink-0 items-center gap-1">
                    {masuk
                        .then(|| {
                            view! { <NotificationBell destination_allowed=destination_allowed /> }
                        })}
                    {user_session
                        .clone()
                        .map(|session| {
                            let nama_pengguna = session.name.clone();
                            view! {
                                <a
                                    href=routes::path::PROFILE
                                    class="flex items-center gap-2.5 rounded-lg px-2 py-1 no-underline transition-colors hover:bg-surface-muted"
                                    title=nama_pengguna.clone()
                                    aria-label=format!("Profil {nama_pengguna}")
                                >
                                    // The employee's own photo, from the /me query the profile page
                                    // already caches — this mount costs no extra request. Falls back to
                                    // their initials, and to the generic circle before /me resolves.
                                    <PegawaiAvatar size=AvatarSize::Small />
                                    <span class="hidden min-w-0 max-w-[14rem] xl:block">
                                        <p class="truncate text-sm font-medium leading-tight text-slate-50">
                                            {nama_pengguna.clone()}
                                        </p>
                                        <p class="truncate text-xs leading-tight text-slate-500">
                                            {session.role.display_name()}
                                        </p>
                                    </span>
                                </a>
                                <button
                                    type="button"
                                    on:click=move |_| keluar()
                                    class="tombol tombol-hantu hidden md:inline-flex"
                                    title="Keluar dari sistem"
                                    aria-label="Keluar"
                                >
                                    <AppIcon icon=SIGN_OUT />
                                    <span class="hidden xl:inline">"Keluar"</span>
                                </button>
                            }
                        })}
                </div>
            </div>

            // Laci menu di layar sempit: setinggi layar dikurangi bilah atas dan BISA DIGULIR. Dulu isinya
            // yang lebih tinggi dari layar HP terpotong dan butir di bawahnya tak bisa dijangkau. Tertutup
            // berarti `hidden`: tautan yang hanya diperkecil masih bisa difokus.
            <div id="laci-menu" class="lg:hidden" class:hidden=move || !mobile_open.get()>
                <div class="max-h-[calc(100dvh-3.625rem)] overflow-y-auto border-t border-garis bg-surface px-3 pb-6">
                    {masuk
                        .then(|| {
                            view! {
                                <DaftarMenu sections=menu_sections />
                                <button
                                    type="button"
                                    on:click=move |_| {
                                        set_mobile_open.set(false);
                                        keluar_di_laci();
                                    }
                                    class="nav-baris mt-4"
                                >
                                    <span class="nav-ikon">
                                        <AppIcon icon=SIGN_OUT size=16 />
                                    </span>
                                    "Keluar"
                                </button>
                            }
                        })}
                </div>
            </div>
        </nav>
    }
}
