//! FAQ — Frequently Asked Questions page.

use crate::components::layout::PageLayout;
use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::CARET_DOWN;

#[component]
pub fn FaqPage() -> impl IntoView {
    let faqs = vec![
        (
            "Bagaimana cara mengajukan kebutuhan BMN?",
            "Buka menu Kebutuhan BMN, Buat baru, isi formulirnya, lalu ajukan. Pengajuan diperiksa berurutan oleh validator wilayah dan validator pusat.",
        ),
        (
            "Bagaimana cara mengganti peran aktif?",
            "Buka menu profil di kanan atas, lalu pilih peran pada daftar Peran Anda. Halaman dimuat ulang, dan menu serta hak akses mengikuti peran itu. Bila daftarnya tidak bisa diklik, semua peran Anda sudah berlaku bersamaan.",
        ),
        (
            "Apa saja peran yang tersedia?",
            "Ada enam peran: Operator Satker (mengelola perlengkapan di satuan kerja), Validator Satker (memverifikasi usulan izin pemakaian BMN di satuan kerja), Approver Satker (kuasa pengguna barang: menyetujui izin pemakaian BMN), Validator Wilayah (verifikasi tingkat Kejaksaan Tinggi), Validator Pusat (verifikasi akhir di Kejaksaan Agung), dan Administrator (data master, templat, jejak audit, pengguna, dan peran). Hak akses tiap peran ada di menu Admin, Otorisasi.",
        ),
        (
            "Bagaimana cara mencetak kode QR aset?",
            "Buka menu Bank aset, Cetak kode QR. Centang aset yang labelnya ingin dicetak, lalu tekan Pratinjau dan cetak.",
        ),
        (
            "Bagaimana proses penghapusan BMN?",
            "Buka menu Pengelolaan BMN, Penghapusan, lalu buat usulan baru. Isi formulirnya dan lampirkan dokumen pendukung. Usulan diperiksa berjenjang sampai SK penghapusan terbit.",
        ),
        (
            "Bagaimana cara melihat laporan?",
            "Kebutuhan BMN dan Pakaian dinas punya menu Laporan. Isinya bisa disaring, lalu diunduh sebagai Excel atau PDF.",
        ),
        (
            "Data SIMAN tidak cocok, bagaimana?",
            "Data SIMAN diperbarui otomatis. Bila ada yang tidak cocok, hubungi layanan LAPAK (WhatsApp Biro Perlengkapan) lewat menu Bantuan, Helpdesk.",
        ),
        (
            "Bagaimana cara mengajukan pakaian dinas?",
            "Buka menu Pakaian dinas, Pengajuan, pilih periode yang sedang dibuka, isi ukuran pegawai satker Anda, lalu ajukan.",
        ),
    ];

    let open_idx = RwSignal::new(None::<usize>);

    view! {
        <PageLayout
            title="Tanya jawab"
            description="Pertanyaan yang sering diajukan tentang SIMPEL"
        >
            <div class="kartu overflow-hidden">
                {faqs
                    .into_iter()
                    .enumerate()
                    .map(|(i, (question, answer))| {
                        view! {
                            <div class="border-b border-garis last:border-b-0">
                                <button
                                    type="button"
                                    on:click=move |_| {
                                        open_idx
                                            .update(|o| *o = if *o == Some(i) { None } else { Some(i) })
                                    }
                                    class="flex w-full items-center justify-between px-5 py-4 text-left transition-colors hover:bg-surface-muted"
                                >
                                    <span class="text-sm font-medium text-slate-100">
                                        {question}
                                    </span>
                                    <span
                                        class="inline-flex text-slate-500 transition-transform"
                                        class:rotate-180=move || open_idx.get() == Some(i)
                                    >
                                        <AppIcon icon=CARET_DOWN size=10 />
                                    </span>
                                </button>
                                // The open panel takes the height of its answer (a grid row going from
                                // `0fr` to `1fr`), not a fixed `max-h-52`: 208px held about eight lines, so
                                // an answer longer than that was cut off on a phone with no way to scroll
                                // to the rest.
                                <div class=move || {
                                    if open_idx.get() == Some(i) {
                                        "grid grid-rows-[1fr] transition-[grid-template-rows]"
                                    } else {
                                        "grid grid-rows-[0fr] transition-[grid-template-rows]"
                                    }
                                }>
                                    <div class="overflow-hidden">
                                        <p class="px-5 pb-4 text-sm leading-relaxed text-slate-400">
                                            {answer}
                                        </p>
                                    </div>
                                </div>
                            </div>
                        }
                    })
                    .collect_view()}
            </div>
        </PageLayout>
    }
}
