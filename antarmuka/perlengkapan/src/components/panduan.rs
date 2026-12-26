//! Panduan Pengguna — user guide page.

use crate::components::layout::{PageLayout, SectionCard};
use leptos::prelude::*;

#[component]
pub fn PanduanPengguna() -> impl IntoView {
    let guides = vec![
        (
            "Dasbor",
            "Ringkasan aset, pengajuan yang menunggu Anda, dan kegiatan terbaru.",
            vec![
                "Angka mengikuti satuan kerja dan peran Anda",
                "Saring per wilayah, satker, jenis, atau tahun perolehan",
                "Ganti peran aktif lewat menu profil di kanan atas",
            ],
        ),
        (
            "Bank aset",
            "Daftar BMN dari SIMAN: cari, saring, dan cetak label kode QR.",
            vec![
                "Saring berdasarkan kategori, kondisi, atau satker",
                "Buka satu aset untuk melihat seluruh datanya",
                "Cetak kode QR untuk label fisik",
            ],
        ),
        (
            "Kebutuhan BMN",
            "Pengajuan analisis kebutuhan barang milik negara.",
            vec![
                "Buat pengajuan baru lewat menu Buat baru",
                "Isi barang yang dibutuhkan beserta jumlah dan alasannya",
                "Pantau status pengajuan di halaman Daftar",
                "Unduh rekap di halaman Laporan",
            ],
        ),
        (
            "Pakaian dinas",
            "Pengumpulan ukuran pakaian dinas pegawai per satker.",
            vec![
                "Ukuran pegawai diisi dari halaman Pengajuan, per satker",
                "Periode pengajuan dan progresnya ada di halaman Pengajuan",
                "Jenis pakaian yang tersedia ada di halaman Jenis",
            ],
        ),
        (
            "Pengelolaan BMN",
            "Pemakaian dan penghapusan BMN.",
            vec![
                "Ajukan izin di halaman Pemakaian BMN",
                "Usulkan aset rusak atau hilang di halaman Penghapusan",
                "Pantau tahap persetujuan di halaman detailnya",
            ],
        ),
    ];

    view! {
        <PageLayout
            title="Panduan pengguna"
            description="Apa yang ada di tiap menu dan dari mana memulainya"
        >
            <div class="flex flex-col gap-4">
                {guides
                    .into_iter()
                    .map(|(title, desc, steps)| {
                        view! {
                            <SectionCard title=title.to_string()>
                                <p class="mb-3 max-w-3xl text-sm text-slate-400">{desc}</p>
                                <ul class="flex list-disc flex-col gap-1.5 pl-5 marker:text-slate-500">
                                    {steps
                                        .into_iter()
                                        .map(|step| {
                                            view! {
                                                <li class="text-sm text-slate-200">{step}</li>
                                            }
                                        })
                                        .collect_view()}
                                </ul>
                            </SectionCard>
                        }
                    })
                    .collect_view()}
            </div>
        </PageLayout>
    }
}
