//! Pengisian ukuran pakaian dinas satu satker.
//!
//! Operator membuka pengajuannya, melihat daftar pegawai satkernya sendiri, dan memilih ukuran
//! LANGSUNG di sel tabel: tiap perubahan tersimpan sendiri pada barisnya (tanpa tombol aksi per
//! baris) dan masih ada setelah halaman dimuat ulang. Lalu "Ajukan" sekali di akhir. Untuk satker
//! besar ada jalur Excel di atas daftar (`features/pakaian_dinas/excel_ukuran.rs`): unduh, isi di
//! luar aplikasi, unggah kembali.
//!
//! Dua hal yang membentuk rancangan ini:
//!
//! - **Kolomnya milik kampanye, bukan ditulis mati.** Pengajuan memilih
//!   spesifikasi mana yang diminta, jadi kampanye PDH memunculkan kolom
//!   Pakaian Dinas / Celana / Sepatu Dinas, dan kampanye lain memunculkan
//!   miliknya sendiri. Tiga kolom baju/celana/sepatu yang dipatok di kode akan
//!   salah pada kampanye pertama yang tidak berbentuk begitu.
//! - **Simpan per pegawai, bukan satu kiriman raksasa di akhir.** Satker besar
//!   berisi ratusan orang; kehilangan seluruhnya karena satu kegagalan di
//!   langkah terakhir adalah kerugian yang tidak perlu. simpelv1 menyimpan
//!   semuanya di hidden input lalu satu tombol Simpan — bagian itu tidak
//!   diikuti. Kini penyimpanan terjadi tiap sel berubah, dan hasilnya terlihat per baris
//!   ("Menyimpan…", "Tersimpan", atau alasan gagal beserta "Coba lagi").
//! - **Satu permintaan per baris pada satu waktu** (`Antrean`). Penyimpanan menimpa seluruh isi
//!   baris, jadi dua perubahan beruntun tak boleh berlomba: yang tiba terakhir di server harus yang
//!   paling baru. Perubahan kedua menunggu, lalu dikirim dengan keadaan terbaru.
//! - **Selama ada baris yang belum tersimpan, "Ajukan", unggah Excel, dan pengeluaran pegawai
//!   menunggu.** Yang pertama akan mengajukan data yang tak sama dengan layar; dua lainnya memuat
//!   ulang daftar dan membuang suntingan yang gagal tanpa kabar.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_fetch::QueryClient;
use leptos_router::hooks::use_params_map;

use crate::api::pakaian_dinas::{
    PengajuanPakaianItem, PengajuanSatkerAktivitas, RosterPegawai, RosterPengisian,
    SimpanUkuranPegawaiRequest, UkuranPegawaiItem, ValidatorActionRequest, catat_ekspor_roster,
    fetch_master_ukuran, fetch_pakaian_satker_aktivitas, fetch_roster_pengisian,
    kampanye_ada_pilihan_hijab, keluarkan_pegawai_dari_pengajuan, process_validator_action,
    simpan_ukuran_pegawai,
};
use crate::components::layout::{ErrorState, LoadingState, PageLayout, SectionCard};
use crate::components::workflow_ui::{ActionTone, ConfirmDialog};
use crate::features::pakaian_dinas::api::{
    HasilImporUkuran, fetch_ukuran_grup, hitung_pengisian, kelompokkan_ukuran, keterangan_ukuran,
    masukkan_kembali_pegawai, peta_pengisian,
};
use crate::features::pakaian_dinas::excel_ukuran::ExcelPengisian;
use lib_ui::components::data_table::{
    ExportBar, SearchBox, SearchEmpty, TabelEkspor, TableSearch, matches_all, search_haystack,
    search_terms,
};
use lib_ui::components::icon::AppIcon;
use lib_ui::hooks::use_toast::use_toast;
use lib_ui::utils::formatters::{format_iso_local, format_iso_wib};
use phosphor_leptos::{ARROW_LEFT, CHECK_CIRCLE, PAPER_PLANE_TILT, USER_MINUS, WARNING_CIRCLE};

/// Kotak isian di dalam sel tabel: lebih rapat daripada formulir, supaya satu baris tetap muat.
const SEL: &str = "focus-ring w-full min-w-[7rem] rounded-lg border border-tinta/10 \
                   bg-tinta/[0.04] px-2 py-1.5 text-sm text-slate-100 disabled:opacity-60";
/// Sama dengan `SEL`, tetapi redup: kotak pilihan yang belum diisi tak boleh tampak seperti yang
/// sudah berisi "Pilih".
const SEL_KOSONG: &str = "focus-ring w-full min-w-[7rem] rounded-lg border border-tinta/10 \
                          bg-tinta/[0.04] px-2 py-1.5 text-sm text-slate-400 disabled:opacity-60";

/// Kunci roster: pengajuan, satker, kemunculan halaman, pencacah muat ulang. Kemunculan halaman ikut
/// kunci supaya membuka halaman ini lagi TIDAK dijawab dari salinan tersimpan roster yang dimuat
/// sebelum ukuran-ukuran barusan disimpan: tanpa itu operator yang pergi lalu kembali melihat
/// ukuran lama, mengisinya lagi, dan menimpa yang sudah benar.
async fn query_roster(
    key: (String, String, u32, i32),
) -> Result<RosterPengisian, crate::api::AppError> {
    let (pengajuan_id, satker_code, kemunculan, muat_ulang) = key;
    let kunci_penuh = (
        pengajuan_id.clone(),
        satker_code.clone(),
        kemunculan,
        muat_ulang,
    );
    // Penyimpanan roster INI yang masih terbang dari kemunculan sebelumnya (halaman ditinggalkan
    // selagi permintaannya terbang) harus mendarat dulu. Menunggu TANPA batas: ia menulis seluruh isi
    // sebuah baris, jadi tabel yang dibuka selagi ia masih bisa mendarat akan ditimpa olehnya. Yang
    // menjamin penantian ini berakhir adalah tenggat tiap permintaan simpan, bukan angka di sini.
    let kunci: KunciRoster = (pengajuan_id.clone(), satker_code.clone());
    tunggu_penyimpanan_selesai(&kunci).await;
    // Pembacaan ini dimulai SESUDAH setiap percobaan kirim yang sudah lewat: tandai (lihat `URUTAN`).
    let urutan = urutan_berikut();
    let hasil = fetch_roster_pengisian(pengajuan_id, satker_code).await;
    if hasil.is_ok() {
        DIMUAT.with(|m| m.borrow_mut().insert(kunci_penuh, urutan));
    }
    hasil
}

/// Nomor urut monoton untuk membandingkan SEBELUM dan SESUDAH tanpa jam dinding: tiap pembacaan roster dan
/// tiap percobaan kirim mengambil satu.
///
/// Halaman roster dibangun ulang sekali saat ditinggalkan (closure `Suspense` dievaluasi ulang ketika
/// rute berganti; terukur, penyebabnya tak ditelusuri), dari data yang dibaca SEBELUM percobaan simpan
/// terakhir. Pemulihan draf dari data semacam itu salah dua kali: ia menilai "tak ada yang tersisa" karena
/// data lamanya kebetulan sama dengan pilihan akhir, dan titipannya habis terpakai sebelum halaman yang
/// sungguhan dibuka dengan data yang segar.
static URUTAN: AtomicU64 = AtomicU64::new(0);

fn urutan_berikut() -> u64 {
    URUTAN.fetch_add(1, Ordering::SeqCst) + 1
}

thread_local! {
    /// Nomor urut pembacaan tiap roster yang dimuat (kunci penuh `query_roster`): data itu dibaca SESUDAH
    /// semua percobaan kirim bernomor lebih kecil.
    static DIMUAT: RefCell<HashMap<(String, String, u32, i32), u64>> = RefCell::new(HashMap::new());
}

/// Nomor urut pembacaan data sebuah roster; 0 (paling lama) bila tak diketahui, yang berarti "jangan
/// pulihkan dari data ini".
fn dimuat_dari(kunci: &(String, String, u32, i32)) -> u64 {
    DIMUAT.with(|m| m.borrow().get(kunci).copied().unwrap_or(0))
}

/// Pencacah kemunculan halaman pengisian, untuk kunci [`query_roster`].
static KEMUNCULAN_HALAMAN: AtomicU32 = AtomicU32::new(0);

/// Identitas sebuah roster: pengajuan dan kode satker.
type KunciRoster = (String, String);

thread_local! {
    /// Penyimpanan baris yang sedang terbang, dihitung per roster. `ArcRwSignal`, bukan `RwSignal`:
    /// ia tak terikat pemilik reaktif mana pun, jadi tetap ada dan tetap bisa dibaca halaman yang dibuka
    /// kemudian, sesudah halaman yang memulai penyimpanan itu ditinggalkan dan sinyalnya dibuang.
    static TERBANG: ArcRwSignal<HashMap<KunciRoster, usize>> = ArcRwSignal::new(HashMap::new());
}

fn tambah_terbang(peta: &mut HashMap<KunciRoster, usize>, kunci: &KunciRoster) {
    *peta.entry(kunci.clone()).or_insert(0) += 1;
}

fn kurangi_terbang(peta: &mut HashMap<KunciRoster, usize>, kunci: &KunciRoster) {
    if let Some(n) = peta.get_mut(kunci) {
        *n = n.saturating_sub(1);
        if *n == 0 {
            peta.remove(kunci);
        }
    }
}

/// Penanda satu penyimpanan yang sedang terbang; berkurang sendiri di tiap jalan keluar (`Drop`).
struct Penerbangan {
    kunci: KunciRoster,
}

impl Penerbangan {
    fn mulai(kunci: KunciRoster) -> Self {
        pasang_penjaga_tertinggal();
        TERBANG.with(|s| s.update(|m| tambah_terbang(m, &kunci)));
        Self { kunci }
    }
}

impl Drop for Penerbangan {
    fn drop(&mut self) {
        TERBANG.with(|s| s.update(|m| kurangi_terbang(m, &self.kunci)));
    }
}

/// Suntingan baris yang tak sempat terkirim karena penyimpanan sebelumnya gagal, padahal halamannya
/// sudah ditinggalkan. Penyimpanan yang timeout BELUM tentu gagal (handler meng-commit lalu membaca
/// roster, jadi balasan yang lambat tak membuktikan tulisannya gagal), jadi suntingan yang mengantre
/// tak boleh dibuang bersama antreannya: ia dititipkan di sini, di luar halaman, dan roster yang dibuka
/// lagi mengembalikannya sebagai draf yang bisa dicoba ulang. Tidak dikirim otomatis: hasil tulis yang
/// pertama belum diketahui, dan mengirim ulang sebelum roster dibaca segar bisa ditimpa olehnya.
///
/// Yang dititipkan seluruh baris, tetapi yang boleh dikembalikan ke server hanya kolom yang BENAR-BENAR
/// diubah operator: penyimpanan mengganti seluruh isi baris, jadi mengembalikan semuanya akan
/// menghapus ukuran yang sementara itu disimpan dari tab lain. Karena itu `dasar` ikut dititipkan,
/// sebagai pembanding untuk mengetahui kolom mana yang disunting (lihat `pulihkan_draf`).
#[derive(Clone, Debug, PartialEq)]
struct Titipan {
    /// Keadaan baris yang TERBARU (kumulatif: tiap snapshot memuat seluruh baris).
    isi: IsiBaris,
    /// Isi baris di server pada saat suntingan ini dimulai (`KirimBaris::dasar`).
    dasar: IsiBaris,
    /// Isi yang pernah DICOBA dikirim sejak `dasar` dan belum pernah dijawab berhasil. Handler meng-commit
    /// lalu membaca roster, jadi permintaan yang gagal (terutama timeout) bisa saja sudah mendarat di
    /// server. Tanpa ini, tulisan tab ini sendiri tak bisa dibedakan dari perubahan di tempat lain.
    dicoba: Vec<IsiBaris>,
    /// Nomor urut percobaan kirim terakhir (`URUTAN`). Titipan hanya boleh dipulihkan dari data yang dibaca
    /// SESUDAH nomor ini; data yang lebih lama tak tahu apa yang terjadi pada percobaan itu.
    urutan: u64,
    /// Alasan penyimpanan terakhir gagal, untuk ditampilkan di baris saat dikembalikan.
    alasan: String,
}

thread_local! {
    static TITIPAN: RefCell<HashMap<(KunciRoster, String), Titipan>> = RefCell::new(HashMap::new());
}

/// Titipkan suntingan sebuah baris. Yang lebih baru menggantikan yang lama untuk baris yang sama.
fn titip(roster: &KunciRoster, nip: &str, titipan: Titipan) {
    pasang_penjaga_tertinggal();
    TITIPAN.with(|m| {
        m.borrow_mut()
            .insert((roster.clone(), nip.to_string()), titipan);
    });
}

/// Ukuran sebuah kolom, dinormalkan: kolom yang tak ada dan yang berisi spasi sama dengan kosong.
fn ukuran_di<'a>(nilai: &'a HashMap<String, String>, kolom: &str) -> &'a str {
    nilai.get(kolom).map_or("", |v| v.trim())
}

/// Satu kolom yang operator ubah di draf DAN yang sejak draf itu dimulai sudah berubah juga di server
/// (mis. dari tab lain), ke nilai yang berbeda dari pilihan operator.
#[derive(Clone, Debug, PartialEq)]
struct Bentrok {
    /// `pakaian_id` kolomnya.
    kolom: String,
    milik_anda: String,
    di_server: String,
}

/// Isi baris sesudah draf diterapkan ke isi yang baru dibaca dari server.
#[derive(Clone, Debug, PartialEq)]
struct Pemulihan {
    isi: IsiBaris,
    bentrok: Vec<Bentrok>,
}

/// Terapkan HANYA kolom yang disunting operator ke isi baris yang segar dari server.
///
/// Sebuah kolom "disunting" bila dasar, isi yang pernah dicoba kirim (`dicoba`), dan pilihan akhir (`draf`)
/// tidak semuanya sama: kolom yang tak pernah disentuh tab ini selalu memakai nilai server, jadi yang
/// disimpan tab lain tak hilang. Untuk kolom yang disunting, dengan `s` nilai server sekarang:
///
/// - `s` sudah sama dengan pilihan akhir: tak ada yang perlu dikirim;
/// - `s` masih seperti dasar, ATAU sama dengan salah satu isi yang pernah dicoba kirim: pilihan akhir
///   operator dipakai. Yang kedua adalah tulisan tab ini sendiri yang sudah mendarat padahal balasannya
///   tak sampai (handler meng-commit lalu membaca roster). Tulisan itu tak bisa dibedakan dari perubahan
///   tempat lain yang kebetulan sama, jadi pilihan yang lebih baru tidak dibuang atau dilaporkan sebagai
///   bentrok: ia ditawarkan lagi sebagai draf, dan operator sendiri yang memutuskan lewat "Coba lagi";
/// - `s` bernilai lain: bentrok sungguhan. Nilai server dipertahankan dan dilaporkan, bukan dimenangkan
///   diam-diam. Yang sudah tersimpan di server adalah tindakan yang disengaja; draf ini belum pernah sampai.
///
/// Mengosongkan kolom dan hijab juga suntingan. Murni, supaya aturannya teruji.
fn pulihkan_draf(
    segar: &IsiBaris,
    dasar: &IsiBaris,
    dicoba: &[IsiBaris],
    draf: &IsiBaris,
) -> Pemulihan {
    let mut isi = segar.clone();
    let mut bentrok = Vec::new();
    let mut kolom: Vec<&String> = dasar
        .nilai
        .keys()
        .chain(draf.nilai.keys())
        .chain(dicoba.iter().flat_map(|c| c.nilai.keys()))
        .collect();
    kolom.sort();
    kolom.dedup();
    for k in kolom {
        let (d, m) = (ukuran_di(&dasar.nilai, k), ukuran_di(&draf.nilai, k));
        if d == m && dicoba.iter().all(|c| ukuran_di(&c.nilai, k) == m) {
            continue;
        }
        let s = ukuran_di(&segar.nilai, k);
        if s == m {
            continue;
        }
        if s == d || dicoba.iter().any(|c| ukuran_di(&c.nilai, k) == s) {
            if m.is_empty() {
                isi.nilai.remove(k);
            } else {
                isi.nilai.insert(k.clone(), m.to_string());
            }
        } else {
            bentrok.push(Bentrok {
                kolom: k.clone(),
                milik_anda: m.to_string(),
                di_server: s.to_string(),
            });
        }
    }
    // Hijab hanya dua nilai: yang bukan pilihan akhir pasti dasar atau salah satu isi yang dicoba, jadi
    // tak ada bentrok; cukup tahu apakah tab ini pernah menyentuhnya.
    if dasar.hijab != draf.hijab || dicoba.iter().any(|c| c.hijab != draf.hijab) {
        isi.hijab = draf.hijab;
    }
    Pemulihan { isi, bentrok }
}

/// Kalimat untuk operator tentang kolom yang pilihannya tak dipakai karena sudah diubah di tempat lain.
fn catatan_bentrok(bentrok: &[Bentrok], pakaian: &[PengajuanPakaianItem]) -> String {
    let tampil = |v: &str| {
        if v.is_empty() {
            "kosong".to_string()
        } else {
            v.to_string()
        }
    };
    bentrok
        .iter()
        .map(|b| {
            let nama = pakaian
                .iter()
                .find(|p| p.id == b.kolom)
                .map_or(b.kolom.as_str(), |p| p.spesifikasi_nama.as_str());
            format!(
                "{nama}: pilihan Anda ({}) tidak dipakai karena sudah diubah dari tempat lain menjadi {}.",
                tampil(&b.milik_anda),
                tampil(&b.di_server)
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Ada pekerjaan yang tertinggal di luar halaman roster mana pun: penyimpanan yang masih terbang untuk
/// roster yang sudah ditinggalkan, atau suntingan yang dititipkan karena gagal. Dua-duanya hanya hidup di
/// memori tab ini.
fn ada_pekerjaan_tertinggal() -> bool {
    TITIPAN.with(|m| !m.borrow().is_empty())
        || TERBANG.with(|s| s.with_untracked(|m| !m.is_empty()))
}

/// Pasang SEKALI pelindung tutup-tab untuk pekerjaan yang tertinggal. Pelindung milik halaman roster
/// (`peringatkan_saat_tutup`) ikut dibuang bersama halamannya, jadi dari daftar satker, memuat ulang atau
/// menutup tab membuang suntingan yang dititipkan tanpa peringatan. Pelindung ini hidup selama tab
/// terbuka: `window_event_listener` tak terikat pemilik reaktif mana pun, dan pegangannya sengaja
/// tak dipakai untuk `remove()`.
#[cfg(target_arch = "wasm32")]
fn pasang_penjaga_tertinggal() {
    use std::cell::Cell;
    thread_local! {
        static TERPASANG: Cell<bool> = const { Cell::new(false) };
    }
    if TERPASANG.with(|t| t.replace(true)) {
        return;
    }
    let _ = window_event_listener(leptos::ev::beforeunload, |ev| {
        if ada_pekerjaan_tertinggal() {
            ev.prevent_default();
            ev.set_return_value("");
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn pasang_penjaga_tertinggal() {}

/// Ambil titipan HANYA bila data yang sedang dibangun dibaca sesudah percobaan kirim terakhirnya
/// (`dimuat` = nomor urut pembacaan itu). Data yang lebih lama meninggalkan titipannya di tempat: ia akan
/// dipakai pembukaan roster berikutnya, yang membaca data segar.
fn ambil_titipan_jika_segar(roster: &KunciRoster, nip: &str, dimuat: u64) -> Option<Titipan> {
    TITIPAN.with(|m| {
        let mut m = m.borrow_mut();
        let kunci = (roster.clone(), nip.to_string());
        if m.get(&kunci).is_some_and(|t| t.urutan < dimuat) {
            m.remove(&kunci)
        } else {
            None
        }
    })
}

/// Masih ada penyimpanan yang terbang untuk roster ini? Dibaca secara reaktif (untuk pesan menunggu).
fn roster_masih_menyimpan(kunci: &KunciRoster) -> bool {
    TERBANG.with(|s| s.with(|m| m.contains_key(kunci)))
}

fn roster_masih_menyimpan_sekarang(kunci: &KunciRoster) -> bool {
    TERBANG.with(|s| s.with_untracked(|m| m.contains_key(kunci)))
}

/// Menunggu sampai tak ada penyimpanan yang terbang untuk roster ini.
#[cfg(target_arch = "wasm32")]
async fn tunggu_penyimpanan_selesai(kunci: &KunciRoster) {
    while roster_masih_menyimpan_sekarang(kunci) {
        gloo_timers::future::TimeoutFuture::new(50).await;
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn tunggu_penyimpanan_selesai(_kunci: &KunciRoster) {}

/// Pesan yang tampil selagi daftar menunggu penyimpanan yang tertinggal dari halaman sebelumnya.
fn menunggu_penyimpanan_lama(kunci: KunciRoster) -> AnyView {
    let menunggu = Memo::new(move |_| roster_masih_menyimpan(&kunci));
    view! {
        <Show when=move || menunggu.get()>
            <p
                data-testid="pengisian-menunggu"
                role="status"
                class="mt-4 flex items-start gap-2 rounded-lg border border-info-500/20 bg-info-500/10 px-3 py-2 text-sm text-info-300"
            >
                <AppIcon icon=WARNING_CIRCLE />
                "Perubahan sebelumnya masih disimpan. Daftar dibuka begitu semuanya tersimpan, supaya yang baru Anda ubah tidak tertimpa."
            </p>
        </Show>
    }
    .into_any()
}

/// Ketikan di sel teks yang belum di-commit. `change` baru menyala saat fokus pindah, jadi memuat ulang
/// selagi sebuah sel teks masih terfokus tidak menyentuh antrean simpan sama sekali; tanpa catatan
/// ini, peringatan tutup tak tahu ada yang akan hilang. Murni (tanpa sinyal), supaya aturannya teruji.
#[derive(Debug, Default, Clone, PartialEq)]
struct JejakDraf {
    /// Isi kolom pada penyimpanan terakhir (atau saat dimuat): pembanding "sama seperti semula".
    terkomit: HashMap<String, String>,
    /// Kolom yang isinya kini berbeda dari `terkomit`.
    kotor: HashSet<String>,
}

impl JejakDraf {
    fn dari(terkomit: HashMap<String, String>) -> Self {
        Self {
            terkomit,
            kotor: HashSet::new(),
        }
    }

    /// Ketikan baru di satu kolom. `true` bila baris ini kini punya draf. Mengetik lalu menghapus
    /// kembali ke isi semula bukan draf.
    fn ketik(&mut self, kolom: &str, teks: &str) -> bool {
        let semula = self.terkomit.get(kolom).map_or("", String::as_str);
        if semula == teks {
            self.kotor.remove(kolom);
        } else {
            self.kotor.insert(kolom.to_string());
        }
        !self.kotor.is_empty()
    }

    /// Isi baris ini sedang diserahkan ke antrean simpan: semuanya, termasuk ketikan, sudah tertangkap.
    fn komit(&mut self, isi: &HashMap<String, String>) {
        self.terkomit = isi.clone();
        self.kotor.clear();
    }
}

fn kunci_draf(j: &Arc<Mutex<JejakDraf>>) -> MutexGuard<'_, JejakDraf> {
    j.lock().unwrap_or_else(|e| e.into_inner())
}

/// Draf satu baris, dan daftar NIP yang punya draf di tingkat halaman (dibaca peringatan tutup).
#[derive(Clone)]
struct DrafBaris {
    nip: String,
    jejak: Arc<Mutex<JejakDraf>>,
    halaman: RwSignal<HashSet<String>>,
}

impl DrafBaris {
    fn baru(
        nip: String,
        awal: HashMap<String, String>,
        halaman: RwSignal<HashSet<String>>,
    ) -> Self {
        Self {
            nip,
            jejak: Arc::new(Mutex::new(JejakDraf::dari(awal))),
            halaman,
        }
    }

    fn catat(&self, ada: bool) {
        self.halaman.update(|h| {
            if ada {
                h.insert(self.nip.clone());
            } else {
                h.remove(&self.nip);
            }
        });
    }

    fn ketik(&self, kolom: &str, teks: &str) {
        let ada = kunci_draf(&self.jejak).ketik(kolom, teks);
        self.catat(ada);
    }

    fn komit(&self, isi: &HashMap<String, String>) {
        kunci_draf(&self.jejak).komit(isi);
        self.catat(false);
    }
}

/// Boleh sebuah baris mengirim suntingannya? Tidak selagi unggahan Excel berjalan (impor menulis
/// lebih dulu dan simpan baris yang membawa nilai SEBELUM impor menimpanya lagi) dan tidak selagi aksi
/// tingkat-daftar berjalan.
fn baris_boleh_menulis(mengunggah: bool, sibuk: bool) -> bool {
    !mengunggah && !sibuk
}

/// Boleh sebuah aksi yang memuat ulang atau mengajukan daftar dimulai? Tidak selagi ada baris yang
/// belum tersimpan (dikirim atau gagal), aksi lain berjalan, atau unggahan berjalan.
fn aksi_daftar_boleh_mulai(ada_tertunda: bool, sibuk: bool, mengunggah: bool) -> bool {
    !ada_tertunda && !sibuk && !mengunggah
}

/// Keadaan penulisan satu halaman, dipakai bersama oleh panel Excel, baris tabel, dan dialog
/// konfirmasi. Satu tempat, supaya yang menonaktifkan sebuah kontrol dan yang memeriksa ulang di
/// callback-nya selalu membaca aturan yang sama.
#[derive(Clone, Copy)]
struct Gerbang {
    /// Aksi tingkat-daftar sedang berjalan (ajukan, keluarkan, masukkan kembali).
    sibuk: RwSignal<bool>,
    /// NIP baris yang belum tersimpan di server: `false` = sedang dikirim, `true` = gagal.
    tertunda: RwSignal<HashMap<String, bool>>,
    /// Unggahan Excel yang sah sedang berjalan. Dilepas bila unggahan gagal atau tak diterapkan;
    /// bila diterapkan, ia bertahan sampai daftar yang dimuat ulang menggantikan yang lama.
    mengunggah: RwSignal<bool>,
    /// NIP baris yang punya ketikan di sel teks yang belum di-commit. Tak menahan aksi apa pun (menekan
    /// tombol memindahkan fokus dan meng-commit-nya); hanya dibaca peringatan tutup.
    draf: RwSignal<HashSet<String>>,
}

impl Gerbang {
    fn baru() -> Self {
        Self {
            sibuk: RwSignal::new(false),
            tertunda: RwSignal::new(HashMap::new()),
            mengunggah: RwSignal::new(false),
            draf: RwSignal::new(HashSet::new()),
        }
    }

    /// Daftar baru menggantikan yang lama: baris-barisnya baru, jadi tak ada yang tertunda dan
    /// unggahan yang tadi menahan sudah selesai dibaca.
    fn untuk_daftar_baru(&self) {
        self.tertunda.set(HashMap::new());
        self.mengunggah.set(false);
        self.draf.set(HashSet::new());
    }

    fn baris_boleh_menulis(&self) -> bool {
        baris_boleh_menulis(self.mengunggah.get(), self.sibuk.get())
    }

    fn baris_boleh_menulis_sekarang(&self) -> bool {
        baris_boleh_menulis(self.mengunggah.get_untracked(), self.sibuk.get_untracked())
    }

    fn aksi_daftar_boleh_mulai(&self) -> bool {
        aksi_daftar_boleh_mulai(
            self.tertunda.with(|t| !t.is_empty()),
            self.sibuk.get(),
            self.mengunggah.get(),
        )
    }

    fn aksi_daftar_boleh_mulai_sekarang(&self) -> bool {
        aksi_daftar_boleh_mulai(
            self.tertunda.with_untracked(|t| !t.is_empty()),
            self.sibuk.get_untracked(),
            self.mengunggah.get_untracked(),
        )
    }
}

/// Peramban memperingatkan saat tab ditutup atau dimuat ulang selagi ada baris yang belum tersimpan.
/// (Berpindah halaman di dalam aplikasi tak butuh ini: penyimpanan yang berjalan diselesaikan
/// sendiri, lihat `KirimBaris`.)
#[cfg(target_arch = "wasm32")]
fn peringatkan_saat_tutup(gerbang: Gerbang) {
    let pegangan = window_event_listener(leptos::ev::beforeunload, move |ev| {
        let belum_tersimpan = gerbang
            .tertunda
            .try_with_untracked(|t| !t.is_empty())
            .unwrap_or(false)
            || gerbang
                .draf
                .try_with_untracked(|d| !d.is_empty())
                .unwrap_or(false);
        if belum_tersimpan {
            ev.prevent_default();
            ev.set_return_value("");
        }
    });
    on_cleanup(move || pegangan.remove());
}

#[cfg(not(target_arch = "wasm32"))]
fn peringatkan_saat_tutup(_gerbang: Gerbang) {}

async fn query_aktivitas(
    pengajuan_satker_id: String,
) -> Result<Vec<PengajuanSatkerAktivitas>, crate::api::AppError> {
    fetch_pakaian_satker_aktivitas(pengajuan_satker_id).await
}

/// Daftar ukuran per grup, dan grup mana yang isiannya teks bebas (tanpa daftar).
#[derive(Clone, Debug, Default, PartialEq)]
struct DaftarUkuran {
    per_grup: HashMap<String, Vec<String>>,
    /// Kode grup (huruf besar) bertipe `TEKS`: kolomnya berupa kotak teks, bukan pilihan.
    teks: HashSet<String>,
    /// Arti satu ukuran ("lingkar dada 98-102 cm"), kunci `(KODE_GRUP, ukuran)`.
    petunjuk_ukuran: HashMap<(String, String), String>,
}

impl DaftarUkuran {
    /// Keterangan tiap pilihan sebuah grup, untuk yang punya.
    fn petunjuk_pilihan(&self, grup: &str) -> HashMap<String, String> {
        let kode = grup.to_uppercase();
        self.petunjuk_ukuran
            .iter()
            .filter(|((g, _), _)| *g == kode)
            .map(|((_, u), d)| (u.clone(), d.clone()))
            .collect()
    }

    fn is_teks(&self, grup: &str) -> bool {
        self.teks.contains(&grup.to_uppercase())
    }

    fn opsi(&self, grup: &str) -> Vec<String> {
        self.per_grup
            .get(&grup.to_uppercase())
            .cloned()
            .unwrap_or_default()
    }
}

/// Seluruh master ukuran sekali, ditambah tipe tiap grup dari referensi. Daftar ini kecil
/// (puluhan baris) dan sama untuk setiap baris tabel, jadi satu pasang permintaan mengalahkan
/// satu-per-kolom; keduanya berjalan paralel.
async fn query_ukuran(_key: ()) -> Result<DaftarUkuran, crate::api::AppError> {
    let (ukuran, grup) = futures::future::try_join(
        async { fetch_master_ukuran(None).await.map(|r| r.data) },
        fetch_ukuran_grup(false),
    )
    .await?;
    Ok(DaftarUkuran {
        per_grup: kelompokkan_ukuran(&ukuran),
        petunjuk_ukuran: keterangan_ukuran(&ukuran),
        teks: grup
            .into_iter()
            .filter(|g| g.is_teks())
            .map(|g| g.kode.to_uppercase())
            .collect(),
    })
}

/// What the "Ajukan" button waits for the person to confirm: which satker row,
/// and how many of its employees still have no size. The counts are read from
/// the roster already on screen, which is the same server data the submit uses.
#[derive(Clone)]
struct AjukanPending {
    pengajuan_satker_id: String,
    belum: usize,
    total: usize,
    /// Satker tanpa Kejati: pengajuannya langsung ke Validator Pusat, bukan Validator Wilayah.
    jalur_pusat: bool,
}

/// Penerima pengajuan operator, untuk teks tombol dan dialog. Keputusannya di server (`satker_jalur_pusat`);
/// ini hanya agar teksnya tidak menyebut validator yang tak ada untuk satker itu.
fn penerima_pengajuan(jalur_pusat: bool) -> &'static str {
    if jalur_pusat {
        "Validator Pusat"
    } else {
        "Validator Wilayah"
    }
}

#[component]
pub fn PakaianDinasPengisian() -> impl IntoView {
    let params = use_params_map();
    let pengajuan_id =
        move || params.with(|p| p.get("pengajuan_id").unwrap_or_default().to_string());
    let satker_code = move || params.with(|p| p.get("satker_code").unwrap_or_default().to_string());

    let refresh = RwSignal::new(0);
    let kemunculan = KEMUNCULAN_HALAMAN.fetch_add(1, Ordering::Relaxed);
    let client: QueryClient = expect_context();
    let roster = client.local_resource(query_roster, move || {
        (pengajuan_id(), satker_code(), kemunculan, refresh.get())
    });
    let ukuran = client.local_resource(query_ukuran, || ());

    let pesan = RwSignal::new(Option::<String>::None);
    let gerbang = Gerbang::baru();
    let sibuk = gerbang.sibuk;
    // Di tingkat halaman, bukan di daftar: daftar dimuat ulang (impor, keluarkan, masukkan kembali) dan
    // kueri yang sedang diketik tak boleh ikut hilang.
    let pencarian = TableSearch::new();
    peringatkan_saat_tutup(gerbang);
    // Hasil unggah Excel terakhir. Di tingkat halaman, bukan di panelnya: unggahan yang berhasil
    // memuat ulang daftar, dan hasil yang tinggal di dalam daftar ikut terhapus bersamanya.
    let hasil_impor = RwSignal::new(Option::<HasilImporUkuran>::None);
    // Pengajuan yang menunggu konfirmasi "Ajukan" — kalau ada pegawai yang
    // belum mengisi, modal-nya memberi peringatan sebelum tetap mengajukan.
    let konfirmasi = RwSignal::new(Option::<AjukanPending>::None);

    let ajukan = Callback::new(move |pengajuan_satker_id: String| {
        // Dicek ulang tepat sebelum mengajukan: konfirmasinya bisa sudah terbuka sebelum sebuah baris
        // gagal disimpan atau unggahan mulai, dan tombolnya yang nonaktif tak menghentikan yang sudah terbuka.
        if !gerbang.aksi_daftar_boleh_mulai_sekarang() {
            konfirmasi.set(None);
            pesan.set(Some(
                "Masih ada perubahan yang belum tersimpan. Tunggu sampai semuanya tersimpan (atau pilih \"Coba lagi\" pada baris yang gagal), lalu ajukan lagi."
                    .to_string(),
            ));
            return;
        }
        sibuk.set(true);
        pesan.set(None);
        spawn_local(async move {
            let req = ValidatorActionRequest {
                pengajuan_satker_id,
                aksi: "submit".to_string(),
                komentar: None,
                tahap: Some("satker".to_string()),
            };
            match process_validator_action(req).await {
                Ok(_) => refresh.update(|v| *v += 1),
                Err(e) => pesan.set(Some(e.user_message())),
            }
            sibuk.set(false);
        });
    });

    view! {
        <PageLayout
            title="Pengisian Ukuran Pakaian Dinas"
            icon="fas fa-tshirt"
            description="Pilih ukuran tiap pegawai di tabel; setiap perubahan tersimpan otomatis. Ajukan setelah seluruhnya sesuai."
        >
            <Suspense fallback=move || {
                let kunci: KunciRoster = (pengajuan_id(), satker_code());
                view! {
                    <LoadingState />
                    {menunggu_penyimpanan_lama(kunci)}
                }
            }>
                {move || {
                    let (Some(hasil), Some(daftar_ukuran)) = (roster.get(), ukuran.get()) else {
                        return view! { <LoadingState /> }.into_any();
                    };
                    let data = match hasil {
                        Ok(d) => d,
                        Err(e) => return view! { <ErrorState error=e /> }.into_any(),
                    };
                    let daftar_ukuran = match daftar_ukuran {
                        Ok(d) => d,
                        Err(e) => return view! { <ErrorState error=e /> }.into_any(),
                    };
                    halaman(
                        data,
                        pengajuan_id(),
                        daftar_ukuran,
                        pesan,
                        gerbang,
                        pencarian,
                        refresh,
                        konfirmasi,
                        hasil_impor,
                        dimuat_dari(&(pengajuan_id(), satker_code(), kemunculan, refresh.get_untracked())),
                    )
                }}
            </Suspense>

            // Confirmation before submitting to the wilayah validator. The
            // roster is already on screen, so the counts come from it: no extra
            // round-trip, and the number shown is the number the server has.
            {move || {
                konfirmasi
                    .get()
                    .map(|p| {
                        let pesan = format!(
                            "Ukuran {} pegawai satker ini akan diajukan ke {}. Setelah diajukan, ukurannya tidak dapat diubah sampai dikembalikan.",
                            p.total,
                            penerima_pengajuan(p.jalur_pusat),
                        );
                        let warning = (p.belum > 0)
                            .then(|| {
                                format!(
                                    "{} dari {} pegawai belum mengisi ukuran. Anda tetap dapat mengajukan sekarang, tetapi mereka baru bisa dilengkapi bila {} mengembalikan pengajuan ini.",
                                    p.belum, p.total, penerima_pengajuan(p.jalur_pusat),
                                )
                            });
                        let id_lanjut = p.pengajuan_satker_id.clone();
                        let label = if warning.is_some() {
                            "Tetap Ajukan"
                        } else {
                            "Ajukan"
                        };
                        view! {
                            <ConfirmDialog
                                title=format!("Ajukan ke {}?", penerima_pengajuan(p.jalur_pusat))
                                message=pesan
                                warning=warning
                                confirm_label=label.to_string()
                                confirm_tone=ActionTone::Success
                                busy=Signal::derive(move || sibuk.get())
                                on_confirm=Callback::new(move |_: ()| {
                                    konfirmasi.set(None);
                                    ajukan.run(id_lanjut.clone());
                                })
                                on_close=Callback::new(move |_: ()| konfirmasi.set(None))
                            />
                        }
                    })
            }}
        </PageLayout>
    }
}

/// Kode status "Revisi Pelaksana": satker dikembalikan ke operator untuk diperbaiki.
const STATUS_REVISI_PELAKSANA: i32 = 1003;

/// Mengapa pengajuan ini dikembalikan, dan oleh siapa.
///
/// Alasan pengembalian ditulis validator di dialog aksinya dan disimpan pada
/// riwayat satker — tetapi satu-satunya tempat membacanya adalah panel "Lihat
/// Riwayat & Aksi" di halaman daftar satker, satu halaman dan satu klik dari
/// tempat operator memperbaikinya. Halaman pengisian hanya berubah dari "Isi
/// Ukuran" menjadi "Ubah Ukuran", sehingga operator yang membuka tautan
/// "Isi Ukuran Pegawai" tak tahu bahwa ia sedang memperbaiki apa pun, apalagi
/// apa yang harus diperbaiki.
#[component]
fn CatatanRevisi(pengajuan_satker_id: String) -> impl IntoView {
    let client: QueryClient = expect_context();
    let riwayat = client.local_resource(query_aktivitas, move || pengajuan_satker_id.clone());
    view! {
        {move || {
            let acts = riwayat.get().and_then(|r| r.ok())?;
            // Riwayat dari yang terlama; yang dicari pengembalian TERAKHIR.
            let revisi = acts
                .iter()
                .rev()
                .find(|a| a.aktivitas_id == STATUS_REVISI_PELAKSANA)?
                .clone();
            let oleh = [revisi.nama.clone(), revisi.role.clone()]
                .into_iter()
                .flatten()
                .filter(|x| !x.trim().is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let waktu = format_iso_local(&revisi.created_at);
            let catatan = revisi
                .komentar
                .clone()
                .filter(|c| !c.trim().is_empty())
                .unwrap_or_else(|| "Tidak ada catatan.".to_string());
            Some(
                view! {
                    <div
                        data-testid="pengisian-catatan-revisi"
                        class="mt-4 rounded-lg border border-danger-500/30 bg-danger-500/10 px-4 py-3 text-sm text-danger-200"
                    >
                        <p class="flex items-center gap-2 font-semibold">
                            <AppIcon icon=WARNING_CIRCLE />
                            "Dikembalikan untuk diperbaiki"
                        </p>
                        <p class="mt-1 text-xs text-danger-300">{oleh} " · " {waktu}</p>
                        <p class="mt-2 whitespace-pre-line italic">{catatan}</p>
                    </div>
                },
            )
        }}
    }
}

/// Only the satker's OWN operator edits this roster.
///
/// A validator who also holds `operator_satker` may READ any satker in their
/// region (the roster endpoint allows it), but the server confines writes to
/// their own satker (404 otherwise). Enabling the form for someone else's
/// satker would collect sizes that can never be saved.
fn boleh_mengisi(sesi: Option<&crate::features::auth::UserSession>, satker_kode: &str) -> bool {
    let Some(sesi) = sesi else {
        return false;
    };
    sesi.has_role("operator_satker")
        && sesi
            .satker_code
            .as_deref()
            .map(str::trim)
            .is_some_and(|kode| !kode.is_empty() && kode == satker_kode.trim())
}

#[allow(clippy::too_many_arguments)]
fn halaman(
    data: RosterPengisian,
    // `pengajuan_pakaian_dinas.id` dari URL — respons membawa id BARIS satker,
    // bukan id kampanyenya, jadi tautan kembali mengambilnya dari rute.
    pengajuan_id_url: String,
    daftar_ukuran: DaftarUkuran,
    pesan: RwSignal<Option<String>>,
    gerbang: Gerbang,
    pencarian: TableSearch,
    refresh: RwSignal<i32>,
    konfirmasi: RwSignal<Option<AjukanPending>>,
    hasil_impor: RwSignal<Option<HasilImporUkuran>>,
    dimuat: u64,
) -> AnyView {
    // "Sudah diisi" per pegawai yang masih diikutkan, HIDUP: tiap penyimpanan otomatis pada sebuah
    // baris memperbaruinya, jadi hitungan di kepala halaman dan tombol "Ajukan" tak basi. Orang
    // yang dikeluarkan tidak berutang ukuran: ia tak ada di peta ini, jadi tak muncul di
    // penyebut "x dari y sudah diisi" maupun di peringatan "Ajukan" — server (kesiapan) juga
    // tidak menghitungnya.
    let terisi_peta: RwSignal<HashMap<String, bool>> = RwSignal::new(peta_pengisian(&data.pegawai));
    let hitung = Memo::new(move |_| terisi_peta.with(hitung_pengisian));
    let total = Memo::new(move |_| hitung.get().total);
    let terisi = Memo::new(move |_| hitung.get().terisi);

    // Daftar ini baru: tak ada baris yang tertunda, dan unggahan yang tadi menahan sudah selesai dibaca.
    gerbang.untuk_daftar_baru();
    // Baris yang belum tersimpan di server: sedang dikirim (`false`) atau gagal (`true`). Selama ada,
    // "Ajukan", unggah Excel, dan pengeluaran pegawai menunggu: yang pertama akan mengajukan data yang
    // tak sama dengan layar, dua lainnya memuat ulang daftar dan membuang suntingan yang gagal.
    let tertunda = gerbang.tertunda;
    let aksi_daftar_ok = Memo::new(move |_| gerbang.aksi_daftar_boleh_mulai());
    let ada_gagal = Memo::new(move |_| tertunda.with(|t| t.values().any(|g| *g)));
    let jumlah_gagal = Memo::new(move |_| tertunda.with(|t| t.values().filter(|g| **g).count()));

    // Only the satker's own operator edits; a validator or administrator who opens
    // the page is reading it. The server refuses anyone else's write, so the
    // controls would only ever answer an error.
    let boleh_isi = boleh_mengisi(
        crate::features::auth::AuthService::load_session().as_ref(),
        &data.satker_kode,
    );
    let terkunci = !data.dapat_diubah;
    let jalur_pusat = data.jalur_pusat;
    let dapat_diubah = data.dapat_diubah && boleh_isi;
    let pengajuan_satker_id = data.pengajuan_satker_id.clone();
    // `view!` memindahkan nilai ke closure tombol sebelum atribut lain dievaluasi.
    let id_catatan_revisi = data.pengajuan_satker_id.clone();
    // `view!` consumes the URL for the back link before the table is built.
    let id_untuk_tabel = pengajuan_id_url.clone();
    let satker_kode = data.satker_kode.clone();
    let kode_tampil = satker_kode.clone();
    let kode_fallback = satker_kode.clone();
    let pakaian = data.pakaian.clone();

    view! {
        <SectionCard title=data.pengajuan_nama.clone()>
            <a
                href=crate::routes::url::pakaian_satker_list(&pengajuan_id_url)
                class="mb-4 inline-flex items-center gap-2 text-sm text-slate-400 transition hover:text-slate-200"
            >
                <AppIcon icon=ARROW_LEFT size=14 />
                "Kembali ke daftar satker"
            </a>
            <div class="flex flex-wrap items-center justify-between gap-4">
                <div>
                    <p class="text-sm text-slate-300">
                        {data.satker_nama.clone().unwrap_or(kode_fallback)}
                        <span class="ml-2 text-slate-500">{kode_tampil}</span>
                    </p>
                    <p
                        class="mt-1 text-sm tabular-nums text-slate-400"
                        data-testid="pengisian-hitungan"
                    >
                        <span class="font-medium text-slate-200">{move || terisi.get()}</span>
                        " dari "
                        {move || total.get()}
                        " pegawai sudah diisi"
                    </p>
                </div>
                <Show when=move || dapat_diubah>
                    <button
                        type="button"
                        data-testid="ajukan-pengisian"
                        class="inline-flex items-center gap-2 rounded-lg bg-gold-gradient px-5 py-2.5 text-sm font-bold text-navy-950 shadow-sm transition hover:opacity-90 disabled:opacity-50"
                        prop:disabled=move || { !aksi_daftar_ok.get() || terisi.get() == 0 }
                        title=move || {
                            if !aksi_daftar_ok.get() {
                                "Tunggu sampai semua perubahan tersimpan".to_string()
                            } else if terisi.get() == 0 {
                                "Isi ukuran minimal satu pegawai sebelum mengajukan".to_string()
                            } else {
                                format!("Ajukan ke {}", penerima_pengajuan(jalur_pusat))
                            }
                        }
                        on:click={
                            let id = pengajuan_satker_id.clone();
                            move |_| {
                                let h = hitung.get_untracked();
                                konfirmasi
                                    .set(
                                        Some(AjukanPending {
                                            pengajuan_satker_id: id.clone(),
                                            belum: h.belum(),
                                            total: h.total,
                                            jalur_pusat,
                                        }),
                                    )
                            }
                        }
                    >
                        <AppIcon icon=PAPER_PLANE_TILT />
                        {format!("Ajukan ke {}", penerima_pengajuan(jalur_pusat))}
                    </button>
                </Show>
            </div>

            <Show when=move || ada_gagal.get()>
                <p
                    data-testid="pengisian-tertunda"
                    role="alert"
                    class="mt-4 flex items-start gap-2 rounded-lg border border-danger-500/20 bg-danger-500/10 px-3 py-2 text-sm text-danger-300"
                >
                    <AppIcon icon=WARNING_CIRCLE />
                    <span>
                        {move || jumlah_gagal.get()}
                        " baris belum tersimpan. Pilih \"Coba lagi\" pada baris yang bertanda gagal; \"Ajukan\" menunggu sampai semuanya tersimpan."
                    </span>
                </p>
            </Show>

            {(data.aktivitas_id == STATUS_REVISI_PELAKSANA)
                .then(|| view! { <CatatanRevisi pengajuan_satker_id=id_catatan_revisi.clone() /> })}

            {data
                .roster_snapshot_at
                .clone()
                .map(|iso| {
                    view! {
                        <p
                            data-testid="pengisian-snapshot-info"
                            class="mt-4 flex items-start gap-2 rounded-lg border border-info-500/20 bg-info-500/10 px-3 py-2 text-sm text-info-300"
                        >
                            <AppIcon icon=WARNING_CIRCLE />
                            <span>
                                "Data pegawai dikunci per pengajuan ini: "
                                <span class="font-semibold">
                                    {format!("per {}", format_iso_wib(&iso))}
                                </span>
                                ". Daftar ini tidak berubah walau data kepegawaian berubah setelah tanggal tersebut."
                            </span>
                        </p>
                    }
                })}

            <Show when=move || !boleh_isi>
                <p
                    data-testid="pengisian-pemantau"
                    class="mt-4 flex items-start gap-2 rounded-lg border border-info-500/20 bg-info-500/10 px-3 py-2 text-sm text-info-300"
                >
                    <AppIcon icon=WARNING_CIRCLE />
                    "Anda membuka halaman ini sebagai pemantau. Ukuran pegawai hanya diisi dan diajukan oleh operator satker."
                </p>
            </Show>

            <Show when=move || terkunci>
                <p
                    data-testid="pengisian-terkunci"
                    class="mt-4 flex items-start gap-2 rounded-lg border border-warning-500/20 bg-warning-500/10 px-3 py-2 text-sm text-warning-300"
                >
                    <AppIcon icon=WARNING_CIRCLE />
                    "Pengajuan ini sudah diajukan, sehingga ukurannya tidak dapat diubah lagi. Isinya ditampilkan apa adanya."
                </p>
            </Show>

            <Show when=move || pesan.get().is_some()>
                <p class="mt-4 rounded-lg border border-danger-500/20 bg-danger-500/10 px-3 py-2 text-sm text-danger-300">
                    {move || pesan.get()}
                </p>
            </Show>
        </SectionCard>

        <SectionCard title="Daftar Pegawai">
            {if pakaian.is_empty() {
                view! {
                    <p
                        data-testid="pengisian-tanpa-jenis-pakaian"
                        class="rounded-lg border border-warning-500/20 bg-warning-500/10 px-3 py-2 text-sm text-warning-300"
                    >
                        "Pengajuan ini belum memuat satu pun jenis pakaian, jadi tidak ada ukuran yang bisa diisi. Hubungi pengelola pusat."
                    </p>
                }
                    .into_any()
            } else {
                view! {
                    <ExcelPengisian
                        pengajuan_id=id_untuk_tabel.clone()
                        satker_kode=satker_kode.clone()
                        dapat_diubah=dapat_diubah
                        refresh=refresh
                        hasil=hasil_impor
                        tertahan=Signal::derive(move || !aksi_daftar_ok.get())
                        mengunggah=gerbang.mengunggah
                    />
                    {daftar_pegawai(
                        data.pegawai.clone(),
                        pakaian.clone(),
                        dapat_diubah,
                        daftar_ukuran,
                        AksiRoster {
                            pengajuan_id: id_untuk_tabel.clone(),
                            satker_kode: satker_kode.clone(),
                            refresh,
                            pesan,
                            gerbang,
                            pencarian,
                            terlihat: IsianTerlihat::default(),
                            dimuat,
                            status_dicari: false,
                        },
                        terisi_peta,
                    )}
                }
                    .into_any()
            }}
        </SectionCard>
    }
    .into_any()
}

/// What every roster row action needs: which campaign and satker it writes to,
/// plus the page signals (refresh counter, message, busy flag, rows not yet saved).
#[derive(Clone)]
struct AksiRoster {
    pengajuan_id: String,
    satker_kode: String,
    refresh: RwSignal<i32>,
    pesan: RwSignal<Option<String>>,
    gerbang: Gerbang,
    pencarian: TableSearch,
    /// Sinyal isi tiap baris yang sedang tampil, menurut NIP. Ekspor membacanya saat tombol ditekan,
    /// supaya berkas memuat yang tampil di layar (suntingan yang belum tersimpan ikut), bukan salinan
    /// lama dari server.
    terlihat: IsianTerlihat,
    /// Nomor urut pembacaan data roster ini (`DIMUAT`); 0 bila tak diketahui.
    dimuat: u64,
    /// Kata status ikut dalam bahan cari baris. Diisi `daftar_pegawai` dari rosternya, bukan oleh
    /// pembuat `AksiRoster`.
    status_dicari: bool,
}

/// Sinyal isi satu baris: ukuran per pakaian dan pilihan berhijab.
type SinyalBaris = (RwSignal<HashMap<String, String>>, RwSignal<bool>);
type IsianTerlihat = Arc<Mutex<HashMap<String, SinyalBaris>>>;

fn kunci_terlihat(t: &IsianTerlihat) -> MutexGuard<'_, HashMap<String, SinyalBaris>> {
    t.lock().unwrap_or_else(|e| e.into_inner())
}

/// Isi baris itu SEKARANG di layar. `None` bila barisnya tak (lagi) ada, mis. halaman sudah ditinggalkan.
fn baca_isian(terlihat: &IsianTerlihat, nip: &str) -> Option<IsiBaris> {
    let (nilai, hijab) = kunci_terlihat(terlihat).get(nip).copied()?;
    Some(IsiBaris {
        nilai: nilai.try_get_untracked()?,
        hijab: hijab.try_get_untracked()?,
    })
}

/// Kolom "Berhijab" ada hanya untuk yang bisa mengisi, bila kampanye memuat pakaian dari jenis yang
/// menawarkan pilihan hijab (diatur di referensi jenis), dan bila ada pegawai perempuan.
fn ada_kolom_hijab(
    dapat_diubah: bool,
    pakaian: &[PengajuanPakaianItem],
    pegawai: &[RosterPegawai],
) -> bool {
    dapat_diubah
        && kampanye_ada_pilihan_hijab(pakaian)
        && pegawai
            .iter()
            .any(|p| p.jenis_kelamin.eq_ignore_ascii_case("P"))
}

/// Siapa saja yang masuk berkas, menurut layar: pegawai aktif, lalu yang dikeluarkan HANYA bila
/// pemanggil boleh melihat daftarnya (yang lain tak melihatnya, jadi tak menerimanya). Kembaliannya
/// juga memuat apakah kolom Berhijab ada, dan itu mengikuti tabel di layar, yaitu pegawai aktif saja:
/// satu-satunya perempuan yang dikeluarkan tak boleh memunculkan kolom yang tak ada di layar.
fn bahan_ekspor(
    aktif: &[RosterPegawai],
    dikeluarkan: &[RosterPegawai],
    dapat_diubah: bool,
    pakaian: &[PengajuanPakaianItem],
) -> (Vec<RosterPegawai>, bool) {
    let semua = aktif
        .iter()
        .chain(dikeluarkan.iter().filter(|_| dapat_diubah))
        .cloned()
        .collect();
    (semua, ada_kolom_hijab(dapat_diubah, pakaian, aktif))
}

/// Tanda "tidak ada yang perlu diisi" di sel mana pun, di layar DAN di berkas: kolom pakaian milik
/// gender lain, pilihan hijab bagi pria, dan seluruh isian pegawai yang dikeluarkan. Satu tanda untuk
/// keduanya supaya tak berpisah; sel yang KOSONG berarti ukuran yang masih harus dikumpulkan.
const TAK_BERLAKU: &str = "\u{2014}";
const STATUS_AKTIF: &str = "Aktif";
const STATUS_DIKELUARKAN: &str = "Dikeluarkan";

/// Kata status satu pegawai: sel kolom Status di berkas DAN bahan cari, dari satu sumber supaya yang
/// diketik pengguna dan yang tertulis di berkas tak berpisah.
fn status_pegawai(p: &RosterPegawai) -> &'static str {
    if p.dikeluarkan {
        STATUS_DIKELUARKAN
    } else {
        STATUS_AKTIF
    }
}

/// Tabel ekspor dari semua pegawai yang lolos pencarian, dengan isi yang sedang tampil (`baca`), dalam
/// urutan dan kolom yang sama dengan layar. `pegawai` memuat yang aktif dan, bila pemanggil boleh
/// melihatnya, yang dikeluarkan: tabel pegawai aktif dulu, lalu daftar yang dikeluarkan di bawahnya,
/// seperti di layar. Kolom Status ada bila rosternya punya yang dikeluarkan (bukan bila pencariannya
/// menemukan mereka), supaya bentuk berkas tak berubah menurut kata kunci. Murni, supaya teruji tanpa
/// peramban.
fn tabel_ekspor(
    judul: &str,
    pegawai: &[RosterPegawai],
    pakaian: &[PengajuanPakaianItem],
    kolom_hijab: bool,
    kueri: &str,
    baca: impl Fn(&str) -> Option<IsiBaris>,
) -> TabelEkspor {
    let ada_keluar = pegawai.iter().any(|p| p.dikeluarkan);
    let mut kolom: Vec<String> = ["Nama", "NIP", "Jabatan", "Pangkat"]
        .into_iter()
        .map(str::to_string)
        .collect();
    kolom.extend(pakaian.iter().map(|i| i.judul()));
    if kolom_hijab {
        kolom.push("Berhijab".to_string());
    }
    if ada_keluar {
        kolom.push("Status".to_string());
    }
    let mut tabel = TabelEkspor::new(judul, kolom);
    let kata = search_terms(kueri);
    let (aktif, keluar): (Vec<&RosterPegawai>, Vec<&RosterPegawai>) = pegawai
        .iter()
        .filter(|p| matches_all(&bahan_pegawai(p, ada_keluar), &kata))
        .partition(|p| !p.dikeluarkan);
    for p in aktif.into_iter().chain(keluar) {
        let mut sel = vec![
            p.nama.clone(),
            p.nip.clone(),
            p.jabatan.clone().unwrap_or_default(),
            p.pangkat.clone().unwrap_or_default(),
        ];
        if p.dikeluarkan {
            // Tak punya isian untuk dikumpulkan: tanda yang sama dengan sel yang tak berlaku.
            sel.extend(pakaian.iter().map(|_| TAK_BERLAKU.to_string()));
            if kolom_hijab {
                sel.push(TAK_BERLAKU.to_string());
            }
            sel.push(status_pegawai(p).to_string());
        } else {
            // Tanpa baris hidup (tak seharusnya terjadi), pakai isi di server daripada membuang pegawainya.
            let isi = baca(&p.nip).unwrap_or_else(|| IsiBaris {
                nilai: p
                    .ukuran
                    .iter()
                    .map(|u| (u.pakaian_id.clone(), u.ukuran.clone()))
                    .collect(),
                hijab: p.with_hijab,
            });
            sel.extend(pakaian.iter().map(|i| {
                if i.berlaku_untuk(&p.jenis_kelamin) {
                    isi.nilai.get(&i.id).cloned().unwrap_or_default()
                } else {
                    TAK_BERLAKU.to_string()
                }
            }));
            if kolom_hijab {
                let perempuan = p.jenis_kelamin.eq_ignore_ascii_case("P");
                sel.push(match (perempuan, isi.hijab) {
                    (false, _) => TAK_BERLAKU.to_string(),
                    (true, true) => "Ya".to_string(),
                    (true, false) => "Tidak".to_string(),
                });
            }
            if ada_keluar {
                sel.push(status_pegawai(p).to_string());
            }
        }
        tabel.tambah(sel);
    }
    tabel
}

/// Status ikut dicari tepat selama kolom Status ada di berkas: daftar yang dikeluarkan tampil (hanya
/// untuk yang bisa menyunting) dan roster memilikinya. Sama dengan syarat `bahan_ekspor` menyertakan
/// yang dikeluarkan; testnya menjaga keduanya tak berpisah.
fn status_ikut_dicari(dapat_diubah: bool, jumlah_dikeluarkan: usize) -> bool {
    dapat_diubah && jumlah_dikeluarkan > 0
}

/// Bahan pencarian satu pegawai: nama, NIP, jabatan, pangkat, dan, bila `dengan_status`, kata statusnya
/// (`Aktif` / `Dikeluarkan`, lihat `status_pegawai`). Status ikut dicari tepat selama kolom Status ada
/// di berkas, yaitu saat daftar yang dikeluarkan tampil dan roster memilikinya: yang diketik orang
/// ("dikeluarkan") menemukan baris yang sama dengan yang tertulis di kolom itu. Ukuran tidak ikut, lihat
/// `search_haystack`: baris tak boleh lenyap dari bawah tangan operator tepat saat ukurannya diubah.
fn bahan_pegawai(p: &RosterPegawai, dengan_status: bool) -> String {
    search_haystack([
        Some(p.nama.as_str()),
        Some(p.nip.as_str()),
        p.jabatan.as_deref(),
        p.pangkat.as_deref(),
        dengan_status.then(|| status_pegawai(p)),
    ])
}

/// The employee list plus the people the operator excluded. Excluded people
/// are NOT in the table (they owe no size), but they stay visible with a way
/// back: excluding is a judgement call that gets reversed, and the only other
/// undo was a size form the table no longer offered.
fn daftar_pegawai(
    pegawai: Vec<RosterPegawai>,
    pakaian: Vec<PengajuanPakaianItem>,
    dapat_diubah: bool,
    daftar_ukuran: DaftarUkuran,
    aksi: AksiRoster,
    terisi: RwSignal<HashMap<String, bool>>,
) -> AnyView {
    let (aktif, dikeluarkan): (Vec<_>, Vec<_>) = pegawai.into_iter().partition(|p| !p.dikeluarkan);
    let jumlah_dikeluarkan = dikeluarkan.len();
    // Pencarian menyembunyikan baris, tidak membuatnya ulang: baris memegang suntingan dan status
    // simpan yang tak boleh dibuang. Yang dihitung dan yang ditampilkan berasal dari penyaring yang sama.
    let pencarian = aksi.pencarian;
    // Status ikut dicari selama kolom Status ada di berkas (lihat `bahan_pegawai`).
    let status_dicari = status_ikut_dicari(dapat_diubah, jumlah_dikeluarkan);
    let aksi = AksiRoster {
        status_dicari,
        ..aksi
    };
    let bahan_aktif: Vec<String> = aktif
        .iter()
        .map(|p| bahan_pegawai(p, status_dicari))
        .collect();
    let bahan_keluar: Vec<String> = dikeluarkan
        .iter()
        .map(|p| bahan_pegawai(p, status_dicari))
        .collect();
    let cocok_aktif = Memo::new(move |_| pencarian.count_matching(&bahan_aktif));
    // Daftar dikeluarkan hanya dirender untuk yang bisa menyunting: yang tak dirender tak boleh ikut
    // dihitung, kalau tidak pembaca melihat "1 cocok" tanpa hasil dan tanpa pesan.
    let cocok_keluar = Memo::new(move |_| {
        if dapat_diubah {
            pencarian.count_matching(&bahan_keluar)
        } else {
            0
        }
    });
    let total_cocok = Signal::derive(move || cocok_aktif.get() + cocok_keluar.get());
    let tidak_ada = Memo::new(move |_| pencarian.is_active() && total_cocok.get() == 0);
    let tabel_tersembunyi = Memo::new(move |_| pencarian.is_active() && cocok_aktif.get() == 0);
    let keluar_tersembunyi = Memo::new(move |_| pencarian.is_active() && cocok_keluar.get() == 0);
    let judul_ekspor = format!("Ukuran pakaian dinas {}", aksi.satker_kode);
    // Yang diekspor = yang dihitung kotak cari = yang tampil (lihat `bahan_ekspor`).
    let (untuk_ekspor, kolom_hijab) = bahan_ekspor(&aktif, &dikeluarkan, dapat_diubah, &pakaian);
    let pakaian_ekspor = pakaian.clone();
    let terlihat = aksi.terlihat.clone();
    let ambil_ekspor = Callback::new(move |()| {
        tabel_ekspor(
            &judul_ekspor,
            &untuk_ekspor,
            &pakaian_ekspor,
            kolom_hijab,
            &pencarian.query().get_untracked(),
            |nip| baca_isian(&terlihat, nip),
        )
    });
    let kueri_ekspor = pencarian.query();
    let pengajuan_ekspor = aksi.pengajuan_id.clone();
    let satker_ekspor = aksi.satker_kode.clone();
    let catat_ekspor = Callback::new(move |format: String| {
        let pengajuan_id = pengajuan_ekspor.clone();
        let satker_code = satker_ekspor.clone();
        let search = kueri_ekspor.get_untracked();
        let search = (!search.trim().is_empty()).then_some(search);
        spawn_local(async move {
            if let Err(e) = catat_ekspor_roster(pengajuan_id, satker_code, format, search).await {
                leptos::logging::warn!("gagal mencatat ekspor roster: {e}");
            }
        });
    });
    let tabel_aktif = tabel(
        aktif,
        pakaian,
        dapat_diubah,
        daftar_ukuran,
        aksi.clone(),
        terisi,
    );
    view! {
        <div class="space-y-4">
            <div class="flex flex-wrap items-start justify-between gap-3">
                <div class="min-w-[16rem] flex-1">
                    <SearchBox
                        search=pencarian
                        placeholder="Cari nama, NIP, atau jabatan"
                        count=total_cocok
                        testid="pengisian-cari"
                    />
                </div>
                <ExportBar
                    ambil=ambil_ekspor
                    nonaktif=Signal::derive(move || total_cocok.get() == 0)
                    testid="pengisian-ekspor"
                    on_export=catat_ekspor
                />
            </div>
            <Show when=move || tidak_ada.get()>
                <SearchEmpty search=pencarian noun="pegawai" testid="pengisian-cari" />
            </Show>
            <div class:hidden=move || tabel_tersembunyi.get()>{tabel_aktif}</div>
            {(jumlah_dikeluarkan > 0 && dapat_diubah)
                .then(|| {
                    view! {
                        <div
                            data-testid="pengisian-dikeluarkan"
                            class="rounded-xl border border-tinta/[0.06] bg-tinta/[0.02] px-4 py-3"
                            class:hidden=move || keluar_tersembunyi.get()
                        >
                            <p class="text-sm font-medium text-slate-200">
                                "Dikeluarkan dari pengajuan (" {jumlah_dikeluarkan} ")"
                            </p>
                            <p class="mt-1 text-xs text-slate-500">
                                "Tidak dihitung sebagai belum mengisi. Masukkan kembali bila pegawai ini ternyata memerlukan pakaian dinas."
                            </p>
                            <ul class="mt-3 divide-y divide-tinta/[0.04]">
                                {dikeluarkan
                                    .into_iter()
                                    .map(|p| baris_dikeluarkan(p, aksi.clone()))
                                    .collect_view()}
                            </ul>
                        </div>
                    }
                })}
        </div>
    }
    .into_any()
}

fn baris_dikeluarkan(p: RosterPegawai, aksi: AksiRoster) -> AnyView {
    let nip = p.nip.clone();
    let gerbang = aksi.gerbang;
    let cocok = aksi
        .pencarian
        .row_matches(bahan_pegawai(&p, aksi.status_dicari));
    let diblok = Memo::new(move |_| !gerbang.aksi_daftar_boleh_mulai());
    let on_click = move |_| {
        if !gerbang.aksi_daftar_boleh_mulai_sekarang() {
            return;
        }
        aksi.gerbang.sibuk.set(true);
        aksi.pesan.set(None);
        let (pid, kode, nip) = (
            aksi.pengajuan_id.clone(),
            aksi.satker_kode.clone(),
            nip.clone(),
        );
        spawn_local(async move {
            match masukkan_kembali_pegawai(&pid, &kode, &nip).await {
                Ok(_) => aksi.refresh.update(|v| *v += 1),
                Err(e) => aksi.pesan.set(Some(e.user_message())),
            }
            aksi.gerbang.sibuk.set(false);
        });
    };
    view! {
        <li
            class="flex items-center justify-between gap-3 py-2"
            class:hidden=move || !cocok.get()
        >
            <div>
                <p class="text-sm text-slate-200">{p.nama.clone()}</p>
                <p class="text-xs tabular-nums text-slate-500">{p.nip.clone()}</p>
            </div>
            <button
                type="button"
                data-testid="masukkan-kembali"
                class="rounded-lg border border-tinta/10 px-3 py-1.5 text-sm text-slate-200 transition hover:bg-tinta/[0.04] disabled:opacity-50"
                prop:disabled=move || diblok.get()
                on:click=on_click
                title="Kembalikan pegawai ini ke daftar yang harus diisi"
            >
                "Masukkan kembali"
            </button>
        </li>
    }
    .into_any()
}

const KEPALA: &str = "px-3 py-3 text-left align-bottom text-xs font-medium text-slate-400";
/// Kepala kolom nama: menempel di kiri saat tabel digulir ke samping di layar sempit, supaya orang
/// yang sedang diisi tetap terlihat.
const KEPALA_NAMA: &str = "px-3 py-3 text-left align-bottom text-xs font-medium text-slate-400 \
                           max-md:sticky max-md:left-0 max-md:z-10 max-md:bg-surface-panel";
/// Kolom jabatan disembunyikan di layar sempit: lebarnya dibutuhkan kolom isian.
const KEPALA_JABATAN: &str = "hidden px-3 py-3 text-left align-bottom text-xs font-medium \
                              text-slate-400 md:table-cell";

/// Kepala satu kolom ukuran: hanya judulnya. Tanpa gambar rujukan dan tanpa uraian cara mengukur
/// (permintaan pengguna, dua kali): keduanya memakan tempat di tiap kolom dan tak membantu pengisi
/// yang sudah tahu pakaian apa yang diminta. Arti sebuah ukuran tetap tampil di bawah pilihannya.
fn kepala_kolom(item: &PengajuanPakaianItem) -> AnyView {
    view! {
        <th class=KEPALA>
            <p class="text-slate-200">{item.judul()}</p>
        </th>
    }
    .into_any()
}

fn tabel(
    pegawai: Vec<RosterPegawai>,
    pakaian: Vec<PengajuanPakaianItem>,
    dapat_diubah: bool,
    daftar_ukuran: DaftarUkuran,
    aksi: AksiRoster,
    terisi: RwSignal<HashMap<String, bool>>,
) -> AnyView {
    // Pilihan hijab hanya ada untuk perempuan, dan hanya untuk yang mengisi: bagi pembaca kolom itu
    // hanya akan menampilkan saran profil seolah-olah sudah dipilih.
    let kolom_hijab = ada_kolom_hijab(dapat_diubah, &pakaian, &pegawai);
    let kepala = pakaian.iter().map(|item| kepala_kolom(item)).collect_view();
    view! {
        <div class="overflow-hidden rounded-2xl border border-tinta/[0.06] bg-surface-panel">
            <div class="overflow-x-auto">
                <table
                    data-testid="pengisian-tabel"
                    class="min-w-full divide-y divide-tinta/[0.04]"
                >
                    <thead class="bg-tinta/[0.02]">
                        <tr>
                            <th class=KEPALA_NAMA>"Nama / NIP"</th>
                            <th class=KEPALA_JABATAN>"Jabatan / Pangkat"</th>
                            {kepala}
                            {kolom_hijab.then(|| view! { <th class=KEPALA>"Berhijab"</th> })}
                        </tr>
                    </thead>
                    <tbody class="divide-y divide-tinta/[0.04]">
                        {pegawai
                            .into_iter()
                            .map(|p| {
                                view! {
                                    <BarisPegawai
                                        p=p
                                        pakaian=pakaian.clone()
                                        daftar=daftar_ukuran.clone()
                                        dapat_diubah=dapat_diubah
                                        kolom_hijab=kolom_hijab
                                        aksi=aksi.clone()
                                        terisi=terisi
                                    />
                                }
                            })
                            .collect_view()}
                    </tbody>
                </table>
            </div>
        </div>
    }
    .into_any()
}

/// Keadaan penyimpanan otomatis satu baris.
#[derive(Clone, Debug, PartialEq)]
enum StatusSimpan {
    Diam,
    Menyimpan,
    Tersimpan,
    Gagal(String),
    /// Draf yang dikembalikan sudah tak perlu dikirim, tetapi ada kolom yang pilihannya tak dipakai
    /// karena sudah diubah di tempat lain: diberitahukan, tanpa "Coba lagi".
    Bentrok(String),
}

/// Antrean penyimpanan satu baris: paling banyak SATU permintaan berjalan. Penyimpanan menimpa
/// seluruh isi baris, jadi dua permintaan yang berlomba bisa tiba terbalik di server dan yang LAMA
/// menang. Perubahan yang datang selagi sebuah permintaan berjalan hanya menandai bahwa keadaan
/// TERBARU harus dikirim sesudahnya.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Antrean {
    berjalan: bool,
    ulang: bool,
}

impl Antrean {
    /// Ada perubahan baru. `true` bila permintaan harus dimulai sekarang.
    fn minta(&mut self) -> bool {
        if self.berjalan {
            self.ulang = true;
            false
        } else {
            self.berjalan = true;
            true
        }
    }

    /// Satu permintaan berhasil. `true` bila ada perubahan yang datang selagi ia berjalan, dan
    /// keadaan terbaru perlu dikirim lagi (antrean tetap berjalan).
    fn selesai(&mut self) -> bool {
        if std::mem::take(&mut self.ulang) {
            true
        } else {
            self.berjalan = false;
            false
        }
    }

    /// Satu permintaan gagal: berhenti. Suntingan yang menunggu tak hilang, karena keadaan baris
    /// tetap di layar dan "Coba lagi" (atau suntingan berikutnya) mengirim semuanya.
    fn gagal(&mut self) {
        *self = Self::default();
    }
}

/// Isi satu baris yang dikirim ke server.
#[derive(Clone, Debug, Default, PartialEq)]
struct IsiBaris {
    nilai: HashMap<String, String>,
    hijab: bool,
}

/// Antrean penyimpanan satu baris BESERTA keadaan terbarunya, tanpa sinyal. Sinyal ikut dibuang
/// ketika halaman ditinggalkan; kalau keadaan terbaru atau tanda "ada yang menunggu" tinggal di
/// sana, suntingan kedua yang masih mengantre hilang begitu operator berpindah halaman, sementara
/// permintaan pertamanya tetap mendarat. Di sini keduanya dipegang `Arc`, jadi tugas yang sedang
/// berjalan bisa menyelesaikan pekerjaannya sendiri.
#[derive(Debug, Default)]
struct KirimBaris {
    antrean: Antrean,
    /// Isi baris di server sepanjang yang diketahui halaman ini: saat baris dibuat, lalu yang terakhir
    /// berhasil dikirim. Pembanding untuk mengetahui kolom mana yang benar-benar disunting.
    dasar: IsiBaris,
    /// Isi yang pernah dicoba dikirim sejak `dasar` dan belum dijawab berhasil: hasilnya tak pasti, karena
    /// server meng-commit sebelum menjawab. Dititipkan bersama suntingan terbaru (lihat `Titipan::dicoba`).
    dicoba: Vec<IsiBaris>,
    /// Nomor urut percobaan kirim terakhir (`URUTAN`); 0 bila belum pernah mencoba.
    urutan: u64,
    terbaru: IsiBaris,
    /// Alasan penyimpanan terakhir gagal, bila baris ini kini dalam keadaan gagal. Dipegang di sini
    /// (bukan di sinyal) supaya masih terbaca saat halaman dibongkar dan sinyal barisnya dibuang.
    gagal_karena: Option<String>,
}

impl KirimBaris {
    /// Baris yang belum disunting: isinya sama dengan yang ada di server.
    fn baru(dasar: IsiBaris) -> Self {
        Self {
            terbaru: dasar.clone(),
            dasar,
            ..Self::default()
        }
    }

    /// Catat keadaan TERBARU. `true` bila permintaan harus dimulai sekarang. Suntingan baru berarti
    /// baris itu tak lagi "gagal": ia akan dicoba lagi.
    fn ubah(&mut self, isi: IsiBaris) -> bool {
        self.gagal_karena = None;
        self.terbaru = isi;
        self.antrean.minta()
    }

    /// Mulai satu permintaan dengan keadaan TERBARU, dan catat bahwa isi itu pernah dicoba dikirim.
    fn mulai_kirim(&mut self) -> IsiBaris {
        let isi = self.terbaru.clone();
        // Tiap percobaan dicatat sendiri, juga bila isinya sama dengan yang sebelumnya: yang lama bisa
        // saja tak pasti sementara yang ini ditolak pasti, dan yang ditolak tak boleh menghapus yang lama.
        self.dicoba.push(isi.clone());
        self.urutan = urutan_berikut();
        isi
    }

    /// Satu permintaan berhasil, dan `terkirim` adalah isi yang dikirimnya (kini juga isi di server;
    /// penyimpanan mengganti seluruh baris, jadi percobaan sebelumnya yang tak pasti sudah tertimpa).
    /// `true` bila ada suntingan yang menunggu: kirim `terbaru` lagi.
    fn selesai(&mut self, terkirim: IsiBaris) -> bool {
        self.dasar = terkirim;
        self.dicoba.clear();
        self.antrean.selesai()
    }

    /// Satu permintaan gagal. `dikirim` adalah isi yang dikirimnya. Bila `ditolak` (server menolaknya
    /// SEBELUM commit, lihat `ditolak_sebelum_commit`), tak ada yang tertulis dan percobaan itu dibuang
    /// dari catatan: sisanya tetap tak pasti. Bila tidak, hasilnya tak diketahui dan percobaan itu
    /// dipertahankan sebagai kemungkinan sudah ter-commit.
    fn gagal(&mut self, alasan: String, dikirim: &IsiBaris, ditolak: bool) {
        self.antrean.gagal();
        self.gagal_karena = Some(alasan);
        if ditolak && let Some(i) = self.dicoba.iter().rposition(|c| c == dikirim) {
            self.dicoba.remove(i);
        }
    }

    /// Suntingan yang belum tersimpan dan harus dititipkan bila halamannya dibongkar: keadaan terbaru
    /// beserta alasan gagalnya; `None` bila barisnya tak sedang gagal.
    fn untuk_dititipkan(&self) -> Option<Titipan> {
        self.gagal_karena.as_ref().map(|alasan| Titipan {
            isi: self.terbaru.clone(),
            dasar: self.dasar.clone(),
            dicoba: self.dicoba.clone(),
            urutan: self.urutan,
            alasan: alasan.clone(),
        })
    }
}

/// Server menolak simpan ukuran SEBELUM commit, jadi tak ada yang tertulis?
///
/// Hanya jawaban 4xx yang pasti: endpoint itu menjamin bahwa galat sesudah commit (pembacaan roster
/// untuk jawabannya, kegagalan COMMIT) tak pernah 4xx. Yang lain tak pasti dan harus dianggap bisa
/// sudah tersimpan: 5xx, koneksi terputus, tak menjawab dalam batas waktu, dan jawaban yang tak bisa
/// dibaca (server sudah menjawab 200, tetapi isinya tak terproses). Status 4xx yang tak dikenal
/// (`Unknown`) sengaja ikut tak pasti: salah ke arah itu hanya menawarkan pilihan terakhir sekali lagi.
fn ditolak_sebelum_commit(e: &crate::api::AppError) -> bool {
    use crate::api::AppError;
    matches!(
        e,
        AppError::Auth(_)
            | AppError::Forbidden(_)
            | AppError::NotFound(_)
            | AppError::Conflict(_)
            | AppError::Validation(_)
    )
}

fn kunci(k: &Arc<Mutex<KirimBaris>>) -> MutexGuard<'_, KirimBaris> {
    k.lock().unwrap_or_else(|e| e.into_inner())
}

/// Isi permintaan simpan untuk keadaan satu baris: hanya kolom yang berlaku bagi gender pegawai
/// itu dan yang berisi (isian kosong tidak dikirim, dan karena penyimpanan mengganti seluruh isi
/// baris, itulah yang menghapus ukuran yang dikosongkan). Murni, supaya aturannya teruji.
fn bangun_permintaan(
    nilai: &HashMap<String, String>,
    hijab: bool,
    pakaian: &[PengajuanPakaianItem],
    jenis_kelamin: &str,
) -> SimpanUkuranPegawaiRequest {
    SimpanUkuranPegawaiRequest {
        // Pilihan hijab hanya ada untuk perempuan.
        with_hijab: hijab && jenis_kelamin.eq_ignore_ascii_case("P"),
        ukuran: pakaian
            .iter()
            .filter(|p| p.berlaku_untuk(jenis_kelamin))
            .filter_map(|p| {
                let v = nilai.get(&p.id)?.trim();
                (!v.is_empty()).then(|| UkuranPegawaiItem {
                    pakaian_id: p.id.clone(),
                    ukuran: v.to_string(),
                })
            })
            .collect(),
    }
}

/// Ukuran di profil pegawai yang bisa mengisi kolom yang masih kosong: hanya kolom yang berlaku
/// baginya, dan hanya yang memang ditawarkan kolom itu (nilai profil yang tak lagi ada di master
/// dibiarkan untuk dipilih operator). Dipakai satu klik per BARIS, bukan per sel: memakai ulang
/// ukuran lama adalah kasus yang paling sering, dan tiga klik per orang lebih lambat daripada
/// dialog yang digantikan.
fn usulan_untuk_kolom_kosong(
    p: &RosterPegawai,
    pakaian: &[PengajuanPakaianItem],
    daftar: &DaftarUkuran,
    sekarang: &HashMap<String, String>,
) -> Vec<(String, String)> {
    pakaian
        .iter()
        .filter(|item| item.berlaku_untuk(&p.jenis_kelamin))
        .filter(|item| sekarang.get(&item.id).is_none_or(|v| v.trim().is_empty()))
        .filter_map(|item| {
            let saran = p.saran_untuk(&item.id)?;
            let grup = &item.spesifikasi_ukuran_group;
            (daftar.is_teks(grup) || daftar.opsi(grup).iter().any(|o| o == saran))
                .then(|| (item.id.clone(), saran.to_string()))
        })
        .collect()
}

/// Pilihan sebuah kolom. Ukuran yang tersimpan tetapi sudah tak ada di master tetap ditawarkan
/// (di depan): tanpa itu kotak pilihan tampak kosong padahal isinya ada, dan operator mengira
/// kolomnya belum diisi.
fn pilihan_kolom(mut opsi: Vec<String>, tersimpan: Option<&str>) -> Vec<String> {
    if let Some(t) = tersimpan.map(str::trim).filter(|t| !t.is_empty())
        && !opsi.iter().any(|o| o == t)
    {
        opsi.insert(0, t.to_string());
    }
    opsi
}

/// Sel yang tak berlaku bagi gender pegawai ini: ditandai jelas, bukan dibiarkan kosong seperti
/// ukuran yang belum diisi — dua keadaan yang berbeda.
fn sel_tak_berlaku() -> AnyView {
    view! {
        <td class="px-3 py-2 align-top">
            <span class="text-xs text-slate-600" title="Tidak berlaku untuk pegawai ini">
                {TAK_BERLAKU}
            </span>
        </td>
    }
    .into_any()
}

/// Sel ukuran yang hanya dibaca (pembaca, atau pengajuan yang sudah diajukan): teks apa adanya.
fn sel_dibaca(nilai: Option<String>) -> AnyView {
    match nilai {
        Some(v) => {
            // Isian teks (nama dada) bisa sampai 100 karakter: dipotong di sel, utuhnya di tooltip.
            let utuh = v.clone();
            view! {
                <td class="px-3 py-2 align-top text-sm">
                    <span class="block max-w-[14rem] truncate text-slate-100" title=utuh>
                        {v}
                    </span>
                </td>
            }
            .into_any()
        }
        None => view! {
            <td class="px-3 py-2 align-top text-sm">
                <span class="text-xs text-slate-500">"belum diisi"</span>
            </td>
        }
        .into_any(),
    }
}

/// Satu sel ukuran yang bisa diisi: kotak teks untuk grup bertipe TEKS (mis. nama dada), kotak
/// pilihan untuk yang lain, dan arti ukuran yang sedang dipilih di bawahnya.
///
/// Fungsi tersendiri, bukan isi `.map(|item| …)` di dalam `view!`: komentar `//` tak boleh berada
/// di dalam atau tepat sesudah blok kode di dalam `view!` (lihat `antarmuka/AGENTS.md`).
fn sel_isian(
    item: &PengajuanPakaianItem,
    p: &RosterPegawai,
    daftar: &DaftarUkuran,
    nilai: RwSignal<HashMap<String, String>>,
    simpan: Callback<()>,
    boleh: Memo<bool>,
    draf: DrafBaris,
) -> AnyView {
    let id = item.id.clone();
    let grup = item.spesifikasi_ukuran_group.clone();
    let teks = daftar.is_teks(&grup);
    let opsi = pilihan_kolom(daftar.opsi(&grup), p.ukuran_untuk(&item.id));
    let arti = daftar.petunjuk_pilihan(&grup);
    let aria = format!("{} — {}", item.judul(), p.nama);
    let id_arti = id.clone();
    let kosong = {
        let id = id.clone();
        move || nilai.with(|m| m.get(&id).is_none_or(|v| v.trim().is_empty()))
    };
    let kontrol = if teks {
        view! {
            <input
                type="text"
                data-testid="ukuran-teks"
                aria-label=aria
                class=SEL
                maxlength="100"
                placeholder="Tulis isiannya"
                prop:disabled=move || !boleh.get()
                prop:value={
                    let id = id.clone();
                    move || nilai.with(|m| m.get(&id).cloned().unwrap_or_default())
                }
                on:input={
                    let id = id.clone();
                    move |ev| {
                        let v = event_target_value(&ev);
                        draf.ketik(&id, &v);
                        nilai
                            .update(|m| {
                                m.insert(id.clone(), v);
                            });
                    }
                }
                on:change=move |_| simpan.run(())
            />
        }
        .into_any()
    } else {
        view! {
            <select
                data-testid="ukuran-pilihan"
                aria-label=aria
                class=move || if kosong() { SEL_KOSONG } else { SEL }
                prop:disabled=move || !boleh.get()
                prop:value={
                    let id = id.clone();
                    move || nilai.with(|m| m.get(&id).cloned().unwrap_or_default())
                }
                on:change={
                    let id = id.clone();
                    move |ev| {
                        let v = event_target_value(&ev);
                        nilai
                            .update(|m| {
                                if v.is_empty() {
                                    m.remove(&id);
                                } else {
                                    m.insert(id.clone(), v);
                                }
                            });
                        simpan.run(());
                    }
                }
            >
                <option value="">"Pilih"</option>
                {opsi
                    .into_iter()
                    .map(|u| {
                        let keterangan = arti.get(&u).cloned().unwrap_or_default();
                        view! {
                            <option value=u.clone() title=keterangan>
                                {u.clone()}
                            </option>
                        }
                    })
                    .collect_view()}
            </select>
        }
        .into_any()
    };
    let petunjuk_dipilih = daftar.petunjuk_pilihan(&grup);
    view! {
        <td class="px-3 py-2 align-top">
            {kontrol}
            {move || {
                let dipilih = nilai.with(|m| m.get(&id_arti).cloned()).unwrap_or_default();
                petunjuk_dipilih
                    .get(&dipilih)
                    .cloned()
                    .map(|d| {
                        let utuh = d.clone();
                        view! {
                            <p
                                data-testid="ukuran-petunjuk-ukuran"
                                class="mt-1 max-w-[12rem] truncate text-xs text-slate-400"
                                title=utuh
                            >
                                {d}
                            </p>
                        }
                    })
            }}
        </td>
    }
    .into_any()
}

/// Satu baris pegawai dengan isian langsung di selnya. Tiap perubahan menyimpan sendiri; tak ada
/// kolom aksi.
///
/// Baris menyimpan keadaannya sendiri (`nilai`, `hijab`) dan TIDAK ikut dimuat ulang saat
/// penyimpanan berhasil: memuat ulang seluruh daftar setelah tiap pilihan membuang fokus dan
/// posisi gulir orang yang sedang mengisi ratusan baris. Yang dibaca dari jawaban server hanya
/// "sudah diisi atau belum" untuk hitungan di kepala halaman.
#[component]
fn BarisPegawai(
    p: RosterPegawai,
    pakaian: Vec<PengajuanPakaianItem>,
    daftar: DaftarUkuran,
    dapat_diubah: bool,
    kolom_hijab: bool,
    aksi: AksiRoster,
    terisi: RwSignal<HashMap<String, bool>>,
) -> impl IntoView {
    let perempuan = p.jenis_kelamin.eq_ignore_ascii_case("P");
    let nilai_server = p
        .ukuran
        .iter()
        .map(|u| (u.pakaian_id.clone(), u.ukuran.clone()))
        .collect::<HashMap<String, String>>();
    // Suntingan yang gagal terkirim sesudah halaman ini ditinggalkan kembali sebagai draf yang bisa
    // dicoba ulang (hanya bila baris ini memang bisa disunting).
    let titipan = if dapat_diubah {
        ambil_titipan_jika_segar(
            &(aksi.pengajuan_id.clone(), aksi.satker_kode.clone()),
            &p.nip,
            aksi.dimuat,
        )
    } else {
        None
    };
    // Isi baris di server SEKARANG. Yang dikembalikan dari titipan hanya kolom yang disunting operator,
    // diterapkan di atas ini: draf memuat seluruh baris, dan mengirimnya utuh menghapus ukuran yang
    // sementara itu disimpan dari tab lain.
    let segar = IsiBaris {
        nilai: nilai_server.clone(),
        hijab: p.with_hijab,
    };
    let pemulihan = titipan
        .as_ref()
        .map(|t| pulihkan_draf(&segar, &t.dasar, &t.dicoba, &t.isi));
    let (isi_awal, bentrok) = pemulihan.as_ref().map_or_else(
        || (segar.clone(), Vec::new()),
        |pm| (pm.isi.clone(), pm.bentrok.clone()),
    );
    // Ada yang masih harus dikirim? Bila semua suntingan ternyata sudah ada di server, drafnya selesai.
    let ada_draf = pemulihan.as_ref().is_some_and(|pm| pm.isi != segar);
    let catatan = (!bentrok.is_empty()).then(|| catatan_bentrok(&bentrok, &pakaian));
    let nilai = RwSignal::new(isi_awal.nilai.clone());
    let hijab = RwSignal::new(isi_awal.hijab);
    kunci_terlihat(&aksi.terlihat).insert(p.nip.clone(), (nilai, hijab));
    let status = RwSignal::new(match (&titipan, ada_draf, &catatan) {
        (Some(t), true, catatan) => StatusSimpan::Gagal(format!(
            "Perubahan terakhir sebelum Anda meninggalkan halaman belum tersimpan: {}{}",
            t.alasan,
            catatan.as_ref().map_or(String::new(), |c| format!(" {c}"))
        )),
        (Some(_), false, Some(catatan)) => StatusSimpan::Bentrok(catatan.clone()),
        _ => StatusSimpan::Diam,
    });
    // Antrean dan keadaan terbaru hidup di luar sinyal (lihat `KirimBaris`).
    // Baris yang dikembalikan dari titipan tetap dalam keadaan gagal (dengan isinya): ditinggalkan lagi
    // sebelum diselesaikan, ia dititipkan lagi, dengan pembanding yang sama (isi server yang baru dibaca).
    let kirim = Arc::new(Mutex::new(match &titipan {
        Some(t) if ada_draf => KirimBaris {
            dasar: segar.clone(),
            terbaru: isi_awal.clone(),
            gagal_karena: Some(t.alasan.clone()),
            ..KirimBaris::default()
        },
        _ => KirimBaris::baru(segar.clone()),
    }));
    {
        // Baris yang tampil gagal lalu ditinggalkan (halaman dibongkar) tak boleh membuang suntingannya:
        // sinyalnya ikut dibuang, tetapi `kirim` tidak.
        let kirim = Arc::clone(&kirim);
        let roster = (aksi.pengajuan_id.clone(), aksi.satker_kode.clone());
        let nip = p.nip.clone();
        on_cleanup(move || {
            if let Some(t) = kunci(&kirim).untuk_dititipkan() {
                titip(&roster, &nip, t);
            }
        });
    }
    let konfirmasi_keluar = RwSignal::new(false);
    let gerbang = aksi.gerbang;
    let tertunda = gerbang.tertunda;
    let boleh = Memo::new(move |_| gerbang.baris_boleh_menulis());
    let cocok = aksi
        .pencarian
        .row_matches(bahan_pegawai(&p, aksi.status_dicari));
    // Pembanding draf adalah yang tersimpan di server, bukan titipan yang dikembalikan.
    let draf = DrafBaris::baru(p.nip.clone(), nilai_server, gerbang.draf);
    if ada_draf {
        // Seperti baris yang gagal disimpan: Ajukan, unggah, dan keluarkan menunggu sampai diselesaikan.
        tertunda.update(|t| {
            t.insert(p.nip.clone(), true);
        });
    }
    let aksi_ok = Memo::new(move |_| gerbang.aksi_daftar_boleh_mulai());
    let toast = use_toast();

    let simpan = Callback::new({
        let nip = p.nip.clone();
        let nama = p.nama.clone();
        let jk = p.jenis_kelamin.clone();
        let pengajuan_id = aksi.pengajuan_id.clone();
        let satker_kode = aksi.satker_kode.clone();
        let kolom = pakaian.clone();
        let kirim = Arc::clone(&kirim);
        let draf = draf.clone();
        move |_: ()| {
            if !gerbang.baris_boleh_menulis_sekarang() {
                // Kontrolnya dikunci selama ini, jadi jalan ini tak terjangkau dari layar; tetapi
                // suntingan yang sampai ke sini tak boleh dibuang diam-diam.
                status.set(StatusSimpan::Gagal(
                    "Daftar sedang diperbarui; perubahan ini belum tersimpan.".to_string(),
                ));
                tertunda.update(|t| {
                    t.insert(nip.clone(), true);
                });
                return;
            }
            let isi = IsiBaris {
                nilai: nilai.get_untracked(),
                hijab: hijab.get_untracked(),
            };
            // Semua isi baris, termasuk ketikan yang belum di-commit, kini diserahkan ke antrean.
            draf.komit(&isi.nilai);
            if !kunci(&kirim).ubah(isi) {
                return;
            }
            status.set(StatusSimpan::Menyimpan);
            tertunda.update(|t| {
                t.insert(nip.clone(), false);
            });
            let penerbangan = Penerbangan::mulai((pengajuan_id.clone(), satker_kode.clone()));
            let (nip, nama, jk, pengajuan_id, satker_kode, kolom, kirim) = (
                nip.clone(),
                nama.clone(),
                jk.clone(),
                pengajuan_id.clone(),
                satker_kode.clone(),
                kolom.clone(),
                Arc::clone(&kirim),
            );
            spawn_local(async move {
                let _penerbangan = penerbangan;
                // Yang dibaca di sini adalah `kirim`, bukan sinyal baris: halaman bisa sudah
                // ditinggalkan, dan sinyalnya ikut dibuang. Semua penulisan ke sinyal memakai `try_*`.
                loop {
                    let isi = kunci(&kirim).mulai_kirim();
                    let permintaan = bangun_permintaan(&isi.nilai, isi.hijab, &kolom, &jk);
                    let hasil = simpan_ukuran_pegawai(
                        pengajuan_id.clone(),
                        satker_kode.clone(),
                        nip.clone(),
                        permintaan,
                    )
                    .await;
                    match hasil {
                        Ok(roster) => {
                            if let Some(baris) = roster.pegawai.iter().find(|r| r.nip == nip) {
                                let diisi = baris.sudah_diisi;
                                let _ = terisi.try_update(|m| {
                                    m.insert(nip.clone(), diisi);
                                });
                            }
                            if kunci(&kirim).selesai(isi) {
                                continue;
                            }
                            let _ = status.try_set(StatusSimpan::Tersimpan);
                            let _ = tertunda.try_update(|t| {
                                t.remove(&nip);
                            });
                            return;
                        }
                        Err(e) => {
                            let alasan = e.user_message();
                            kunci(&kirim).gagal(alasan.clone(), &isi, ditolak_sebelum_commit(&e));
                            let titipan = kunci(&kirim).untuk_dititipkan();
                            let _ = tertunda.try_update(|t| {
                                t.insert(nip.clone(), true);
                            });
                            if status
                                .try_set(StatusSimpan::Gagal(alasan.clone()))
                                .is_some()
                            {
                                // Halaman sudah ditinggalkan: tak ada baris yang bisa menampilkan galat,
                                // dan antrean berhenti di sini. Suntingan terbaru (yang mungkin belum
                                // pernah dikirim) dititipkan supaya roster yang dibuka lagi bisa
                                // mengembalikannya, dan galatnya disampaikan di tempat yang masih ada.
                                if let Some(titipan) = titipan {
                                    titip(
                                        &(pengajuan_id.clone(), satker_kode.clone()),
                                        &nip,
                                        titipan,
                                    );
                                }
                                toast.error(format!(
                                    "Ukuran {nama} tidak tersimpan: {alasan} Buka daftar pegawai lagi dan pilih \"Coba lagi\" pada barisnya."
                                ));
                            }
                            return;
                        }
                    }
                }
            });
        }
    });

    let keluarkan = Callback::new({
        let nip = p.nip.clone();
        let aksi = aksi.clone();
        move |_: ()| {
            // Dicek ulang tepat sebelum bertindak: prompt konfirmasinya bisa sudah terbuka sebelum
            // baris lain gagal disimpan, dan memuat ulang daftar akan membuang suntingan itu.
            if !gerbang.aksi_daftar_boleh_mulai_sekarang() {
                return;
            }
            if !konfirmasi_keluar.get_untracked() {
                konfirmasi_keluar.set(true);
                return;
            }
            konfirmasi_keluar.set(false);
            aksi.gerbang.sibuk.set(true);
            aksi.pesan.set(None);
            let (pid, kode, nip, aksi) = (
                aksi.pengajuan_id.clone(),
                aksi.satker_kode.clone(),
                nip.clone(),
                aksi.clone(),
            );
            spawn_local(async move {
                match keluarkan_pegawai_dari_pengajuan(pid, kode, nip).await {
                    Ok(_) => aksi.refresh.update(|v| *v += 1),
                    Err(e) => aksi.pesan.set(Some(e.user_message())),
                }
                aksi.gerbang.sibuk.set(false);
            });
        }
    });

    // Ukuran profil yang bisa mengisi kolom kosong baris ini, dalam SATU klik.
    let pakai_usulan = Callback::new({
        let (p, kolom, daftar) = (p.clone(), pakaian.clone(), daftar.clone());
        move |_: ()| {
            let usulan =
                nilai.with_untracked(|m| usulan_untuk_kolom_kosong(&p, &kolom, &daftar, m));
            if usulan.is_empty() {
                return;
            }
            nilai.update(|m| {
                for (id, ukuran) in usulan {
                    m.insert(id, ukuran);
                }
            });
            simpan.run(());
        }
    });
    let ada_usulan = {
        let (p, kolom, daftar) = (p.clone(), pakaian.clone(), daftar.clone());
        Memo::new(move |_| {
            dapat_diubah
                && boleh.get()
                && nilai.with(|m| !usulan_untuk_kolom_kosong(&p, &kolom, &daftar, m).is_empty())
        })
    };

    let sel_ukuran = pakaian
        .iter()
        .map(|item| {
            if !item.berlaku_untuk(&p.jenis_kelamin) {
                sel_tak_berlaku()
            } else if dapat_diubah {
                sel_isian(item, &p, &daftar, nilai, simpan, boleh, draf.clone())
            } else {
                sel_dibaca(p.ukuran_untuk(&item.id).map(str::to_string))
            }
        })
        .collect_view();

    let sudah = {
        let nip = p.nip.clone();
        move || terisi.with(|m| m.get(&nip).copied().unwrap_or(false))
    };
    let aria_hijab = format!("Berhijab — {}", p.nama);
    let aria_keluarkan = format!("Keluarkan {} dari pengajuan", p.nama);
    // Di layar sempit kolom jabatan disembunyikan (lebarnya dibutuhkan kolom isian); isinya pindah
    // ke bawah NIP.
    let jabatan_pangkat = [p.jabatan.clone(), p.pangkat.clone()]
        .into_iter()
        .flatten()
        .filter(|x| !x.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" · ");

    view! {
        <tr
            class="transition-colors hover:bg-tinta/[0.02]"
            class:hidden=move || !cocok.get()
            data-testid="pengisian-baris"
            data-nip=p.nip.clone()
        >
            <td class="px-3 py-2 align-top max-md:sticky max-md:left-0 max-md:z-10 max-md:bg-surface-panel">
                <div class="max-w-[14rem] max-md:max-w-[9rem]">
                    <div class="flex items-start justify-between gap-2">
                        <p class="flex items-center gap-2 text-sm font-medium text-slate-100">
                            {move || {
                                sudah()
                                    .then(|| {
                                        view! {
                                            <span class="text-success-400" title="Sudah diisi">
                                                <AppIcon icon=CHECK_CIRCLE size=14 />
                                            </span>
                                        }
                                    })
                            }} {p.nama.clone()}
                        </p>
                        {dapat_diubah
                            .then(|| {
                                view! {
                                    <Show when=move || !konfirmasi_keluar.get()>
                                        <button
                                            type="button"
                                            data-testid="keluarkan-pegawai"
                                            aria-label=aria_keluarkan.clone()
                                            class="focus-ring shrink-0 rounded-md p-1 text-slate-500 transition-colors hover:text-danger-300 disabled:opacity-50"
                                            title=move || {
                                                if !aksi_ok.get() {
                                                    "Tunggu sampai semua perubahan tersimpan"
                                                } else {
                                                    "Keluarkan dari pengajuan: untuk pegawai yang tidak memerlukan pakaian dinas"
                                                }
                                            }
                                            prop:disabled=move || !aksi_ok.get()
                                            on:click=move |_| keluarkan.run(())
                                        >
                                            <AppIcon icon=USER_MINUS size=16 />
                                        </button>
                                    </Show>
                                }
                            })}
                    </div>
                    <p class="mt-1 text-xs tabular-nums text-slate-500">{p.nip.clone()}</p>
                    {dapat_diubah
                        .then(|| {
                            view! {
                                <p
                                    class="mt-1 flex min-h-[1rem] flex-wrap items-baseline gap-x-3 gap-y-1 text-xs"
                                    aria-live="polite"
                                >
                                    {move || match status.get() {
                                        StatusSimpan::Diam => ().into_any(),
                                        StatusSimpan::Menyimpan => {
                                            view! {
                                                <span
                                                    class="text-slate-400"
                                                    data-testid="status-baris"
                                                >
                                                    "Menyimpan…"
                                                </span>
                                            }
                                                .into_any()
                                        }
                                        StatusSimpan::Tersimpan => {
                                            view! {
                                                <span
                                                    class="text-success-400"
                                                    data-testid="status-baris"
                                                    data-status="tersimpan"
                                                >
                                                    "Tersimpan"
                                                </span>
                                            }
                                                .into_any()
                                        }
                                        StatusSimpan::Bentrok(catatan) => {
                                            view! {
                                                <span
                                                    class="text-warning-300"
                                                    data-testid="status-baris"
                                                    data-status="bentrok"
                                                >
                                                    {catatan}
                                                </span>
                                            }
                                                .into_any()
                                        }
                                        StatusSimpan::Gagal(alasan) => {
                                            view! {
                                                <span
                                                    class="text-danger-300"
                                                    data-testid="status-baris"
                                                    data-status="gagal"
                                                >
                                                    {alasan} " "
                                                    <button
                                                        type="button"
                                                        data-testid="coba-lagi"
                                                        class="focus-ring rounded-sm underline"
                                                        on:click=move |_| simpan.run(())
                                                    >
                                                        "Coba lagi"
                                                    </button>
                                                </span>
                                            }
                                                .into_any()
                                        }
                                    }}
                                    <Show when=move || ada_usulan.get()>
                                        <button
                                            type="button"
                                            data-testid="pakai-usulan"
                                            class="focus-ring rounded-sm text-slate-300 underline decoration-dotted hover:text-slate-100"
                                            title="Isi kolom yang masih kosong dengan ukuran yang sudah tercatat di profil pegawai ini"
                                            on:click=move |_| pakai_usulan.run(())
                                        >
                                            "Pakai ukuran tercatat"
                                        </button>
                                    </Show>
                                </p>
                            }
                        })}
                    {(!jabatan_pangkat.is_empty())
                        .then(|| {
                            view! {
                                <p class="mt-1 text-xs text-slate-500 md:hidden">{jabatan_pangkat}</p>
                            }
                        })}
                    <Show when=move || konfirmasi_keluar.get()>
                        <p class="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
                            <span class="text-danger-300">"Keluarkan pegawai ini?"</span>
                            <button
                                type="button"
                                data-testid="keluarkan-yakin"
                                class="focus-ring rounded-sm font-medium text-danger-300 underline disabled:opacity-50"
                                title=move || {
                                    (!aksi_ok.get())
                                        .then_some("Tunggu sampai semua perubahan tersimpan")
                                }
                                prop:disabled=move || !aksi_ok.get()
                                on:click=move |_| keluarkan.run(())
                            >
                                "Ya, keluarkan"
                            </button>
                            <button
                                type="button"
                                class="focus-ring rounded-sm text-slate-400 underline"
                                on:click=move |_| konfirmasi_keluar.set(false)
                            >
                                "Batal"
                            </button>
                        </p>
                    </Show>
                </div>
            </td>
            <td class="hidden px-3 py-2 align-top md:table-cell">
                <p class="text-sm text-slate-300">
                    {p.jabatan.clone().unwrap_or_else(|| "-".to_string())}
                </p>
                <p class="text-xs text-slate-500">
                    {p.pangkat.clone().unwrap_or_else(|| "-".to_string())}
                </p>
            </td>
            {sel_ukuran}
            {kolom_hijab
                .then(|| {
                    view! {
                        <td class="px-3 py-2 align-top">
                            {if perempuan {
                                view! {
                                    <input
                                        type="checkbox"
                                        data-testid="ukuran-hijab"
                                        aria-label=aria_hijab
                                        class="focus-ring h-4 w-4 disabled:opacity-60"
                                        prop:disabled=move || !boleh.get()
                                        prop:checked=move || hijab.get()
                                        on:change=move |ev| {
                                            hijab.set(event_target_checked(&ev));
                                            simpan.run(());
                                        }
                                    />
                                }
                                    .into_any()
                            } else {
                                view! { <span class="text-xs text-slate-600">{TAK_BERLAKU}</span> }.into_any()
                            }}
                        </td>
                    }
                })}
        </tr>
    }
}

#[cfg(test)]
mod boleh_mengisi_tests {
    use super::boleh_mengisi;
    use crate::features::auth::UserSession;

    fn sesi(roles: &[&str], satker: Option<&str>) -> UserSession {
        UserSession {
            user_id: "u".to_string(),
            username: "u".to_string(),
            name: "U".to_string(),
            email: None,
            nip: None,
            jabatan: None,
            satker_code: satker.map(str::to_string),
            satker_id: None,
            satker_nama: None,
            roles: roles.iter().map(|r| r.to_string()).collect(),
            role: roles.first().copied().unwrap_or("").to_string(),
            expires_at: None,
            ..Default::default()
        }
    }

    #[test]
    fn the_own_satker_operator_may_fill() {
        assert!(boleh_mengisi(
            Some(&sesi(&["operator_satker"], Some("SKR001"))),
            "SKR001"
        ));
        assert!(boleh_mengisi(
            Some(&sesi(&["operator_satker"], Some(" SKR001 "))),
            "SKR001"
        ));
    }

    #[test]
    fn a_dual_role_account_may_read_but_not_fill_another_satker() {
        let s = sesi(&["operator_satker", "validator_wilayah"], Some("SKR001"));
        assert!(boleh_mengisi(Some(&s), "SKR001"));
        assert!(
            !boleh_mengisi(Some(&s), "SKR002"),
            "server menolak simpanan ke satker lain; formulirnya jangan diaktifkan"
        );
    }

    #[test]
    fn readers_and_sessions_without_a_satker_may_not_fill() {
        assert!(!boleh_mengisi(
            Some(&sesi(&["validator_wilayah"], Some("SKR001"))),
            "SKR001"
        ));
        assert!(!boleh_mengisi(
            Some(&sesi(&["operator_satker"], None)),
            "SKR001"
        ));
        assert!(!boleh_mengisi(
            Some(&sesi(&["operator_satker"], Some("  "))),
            "SKR001"
        ));
        assert!(!boleh_mengisi(None, "SKR001"));
    }
}

#[cfg(test)]
mod isian_langsung_tests {
    use std::collections::HashMap;

    use super::{
        Antrean, Bentrok, DaftarUkuran, IsiBaris, JejakDraf, KirimBaris, KunciRoster, Penerbangan,
        TabelEkspor, Titipan, ada_kolom_hijab, ada_pekerjaan_tertinggal, aksi_daftar_boleh_mulai,
        ambil_titipan_jika_segar, bahan_ekspor, bahan_pegawai, bangun_permintaan,
        baris_boleh_menulis, catatan_bentrok, ditolak_sebelum_commit, matches_all, pilihan_kolom,
        pulihkan_draf, roster_masih_menyimpan_sekarang, search_terms, status_ikut_dicari,
        tabel_ekspor, titip, usulan_untuk_kolom_kosong,
    };
    use crate::api::pakaian_dinas::{PengajuanPakaianItem, RosterPegawai, UkuranPegawaiItem};

    fn item(id: &str, grup: &str, gender: Option<&str>) -> PengajuanPakaianItem {
        PengajuanPakaianItem {
            id: id.to_string(),
            jenis_pakaian_nama: "PDH".to_string(),
            spesifikasi_id: format!("spek-{id}"),
            spesifikasi_nama: format!("Kolom {id}"),
            spesifikasi_ukuran_group: grup.to_string(),
            subspesifikasi_id: None,
            subspesifikasi_nama: None,
            subspesifikasi_gender: gender.map(str::to_string),
            gambar_versi: None,
            jenis_ada_pilihan_hijab: true,
        }
    }

    /// Kampanye yang menawarkan pilihan hijab (bawaan), dan yang tidak.
    fn hijab_ada() -> Vec<PengajuanPakaianItem> {
        vec![item("h1", "BAJU", None)]
    }

    fn hijab_tidak() -> Vec<PengajuanPakaianItem> {
        let mut k = item("h2", "BAJU", None);
        k.jenis_ada_pilihan_hijab = false;
        vec![k]
    }

    #[test]
    fn the_hijab_column_follows_whether_the_campaign_offers_it() {
        let campur = vec![
            orang("11", "Budi", "L", None),
            orang("22", "Sari", "P", None),
        ];
        assert!(ada_kolom_hijab(true, &hijab_ada(), &campur));
        assert!(
            !ada_kolom_hijab(true, &hijab_tidak(), &campur),
            "jenis yang tak menawarkan hijab: tak ada kolom walau ada perempuan"
        );
        assert!(
            !ada_kolom_hijab(true, &[], &campur),
            "tanpa kolom pakaian sama sekali tak ada yang menawarkannya"
        );
        let mut gabungan = hijab_tidak();
        gabungan.extend(hijab_ada());
        assert!(
            ada_kolom_hijab(true, &gabungan, &campur),
            "satu jenis yang menawarkannya di antara yang lain cukup"
        );
    }

    #[test]
    fn the_export_has_no_hijab_column_when_the_campaign_does_not_offer_it() {
        let campur = vec![
            orang("11", "Budi", "L", None),
            orang("22", "Sari", "P", None),
        ];
        let (semua, kolom) = bahan_ekspor(&campur, &[], true, &hijab_tidak());
        assert!(!kolom, "layar dan berkas memakai aturan yang sama");
        let tabel = tabel_ekspor("x", &semua, &hijab_tidak(), kolom, "", |_| {
            Some(isi_baris(&[], true))
        });
        assert!(!tabel.kolom.iter().any(|k| k == "Berhijab"));
        assert_eq!(tabel.baris[0].len(), tabel.kolom.len());
    }

    fn peta(pasangan: &[(&str, &str)]) -> HashMap<String, String> {
        pasangan
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn pegawai(jk: &str, saran: &[(&str, &str)]) -> RosterPegawai {
        RosterPegawai {
            nip: "1".to_string(),
            nama: "Pegawai".to_string(),
            jabatan: None,
            pangkat: None,
            gol_kd: None,
            eselon: None,
            jenis_kelamin: jk.to_string(),
            jenis: None,
            foto: None,
            with_hijab: false,
            sudah_diisi: false,
            dikeluarkan: false,
            ukuran: Vec::new(),
            saran: saran
                .iter()
                .map(|(id, u)| UkuranPegawaiItem {
                    pakaian_id: id.to_string(),
                    ukuran: u.to_string(),
                })
                .collect(),
        }
    }

    fn daftar() -> DaftarUkuran {
        DaftarUkuran {
            per_grup: HashMap::from([
                ("BAJU".to_string(), vec!["M".to_string(), "L".to_string()]),
                (
                    "CELANA".to_string(),
                    vec!["30".to_string(), "32".to_string()],
                ),
            ]),
            teks: ["NAMA".to_string()].into_iter().collect(),
            ..DaftarUkuran::default()
        }
    }

    #[test]
    fn only_filled_columns_are_sent_and_blank_ones_are_dropped() {
        let kolom = [
            item("a", "BAJU", None),
            item("b", "BAJU", None),
            item("c", "BAJU", None),
        ];
        let r = bangun_permintaan(
            &peta(&[("a", "L"), ("b", "  "), ("c", " XL ")]),
            false,
            &kolom,
            "L",
        );
        let kirim: Vec<_> = r
            .ukuran
            .iter()
            .map(|u| (u.pakaian_id.as_str(), u.ukuran.as_str()))
            .collect();
        assert_eq!(
            kirim,
            [("a", "L"), ("c", "XL")],
            "kosong tak dikirim; spasi dipangkas"
        );
    }

    #[test]
    fn a_column_that_does_not_apply_to_the_gender_is_never_sent() {
        let kolom = [item("a", "BAJU", None), item("muslimah", "BAJU", Some("P"))];
        let nilai = peta(&[("a", "M"), ("muslimah", "M")]);
        let laki = bangun_permintaan(&nilai, false, &kolom, "L");
        assert_eq!(
            laki.ukuran.len(),
            1,
            "kolom khusus perempuan tak ikut untuk laki-laki"
        );
        let perempuan = bangun_permintaan(&nilai, false, &kolom, "P");
        assert_eq!(perempuan.ukuran.len(), 2);
    }

    #[test]
    fn the_hijab_choice_only_exists_for_women() {
        let kolom = [item("a", "BAJU", None)];
        let nilai = peta(&[("a", "M")]);
        assert!(bangun_permintaan(&nilai, true, &kolom, "P").with_hijab);
        assert!(!bangun_permintaan(&nilai, true, &kolom, "L").with_hijab);
        assert!(!bangun_permintaan(&nilai, false, &kolom, "p").with_hijab);
    }

    #[test]
    fn an_empty_row_is_a_valid_save_that_clears_everything() {
        let r = bangun_permintaan(&HashMap::new(), false, &[item("a", "BAJU", None)], "L");
        assert!(r.ukuran.is_empty());
    }

    #[test]
    fn a_change_made_while_a_save_runs_is_sent_once_afterwards_with_the_newest_state() {
        let mut a = Antrean::default();
        assert!(a.minta(), "tak ada yang berjalan: mulai sekarang");
        assert!(!a.minta(), "yang kedua menunggu");
        assert!(!a.minta(), "yang ketiga menunggu bersama yang kedua");
        assert!(
            a.selesai(),
            "satu pengiriman ulang menutup semua yang menunggu"
        );
        assert!(!a.selesai(), "tak ada lagi yang menunggu: selesai");
        assert!(a.minta(), "dan baris bisa disimpan lagi");
    }

    #[test]
    fn a_save_with_nothing_waiting_ends_the_queue() {
        let mut a = Antrean::default();
        assert!(a.minta());
        assert!(!a.selesai());
        assert_eq!(a, Antrean::default());
    }

    #[test]
    fn a_failed_save_stops_the_queue_and_the_next_edit_starts_a_new_one() {
        let mut a = Antrean::default();
        assert!(a.minta());
        assert!(!a.minta(), "perubahan kedua menunggu");
        a.gagal();
        assert_eq!(
            a,
            Antrean::default(),
            "gagal membersihkan antrean, tak ada yang tertinggal"
        );
        assert!(
            a.minta(),
            "suntingan berikutnya (atau Coba lagi) memulai permintaan baru"
        );
    }

    #[test]
    fn the_profile_fills_only_empty_columns_that_apply_and_that_the_column_offers() {
        let kolom = [
            item("baju", "BAJU", None),
            item("celana", "CELANA", None),
            item("muslimah", "BAJU", Some("P")),
            item("nama", "NAMA", None),
        ];
        let p = pegawai(
            "L",
            &[
                ("baju", "L"),
                ("celana", "99"),
                ("muslimah", "M"),
                ("nama", "BUDI"),
            ],
        );
        let usulan = usulan_untuk_kolom_kosong(&p, &kolom, &daftar(), &HashMap::new());
        assert_eq!(
            usulan,
            [
                ("baju".to_string(), "L".to_string()),
                ("nama".to_string(), "BUDI".to_string()),
            ],
            "celana: 99 tak ditawarkan kolom itu; muslimah: tak berlaku bagi laki-laki; nama: teks bebas",
        );
    }

    #[test]
    fn a_column_the_operator_already_filled_is_not_overwritten_by_the_profile() {
        let kolom = [item("baju", "BAJU", None), item("celana", "CELANA", None)];
        let p = pegawai("L", &[("baju", "L"), ("celana", "32")]);
        let sekarang = peta(&[("baju", "M")]);
        let usulan = usulan_untuk_kolom_kosong(&p, &kolom, &daftar(), &sekarang);
        assert_eq!(usulan, [("celana".to_string(), "32".to_string())]);
        let penuh = peta(&[("baju", "M"), ("celana", "30")]);
        assert!(usulan_untuk_kolom_kosong(&p, &kolom, &daftar(), &penuh).is_empty());
        let spasi = peta(&[("baju", "  ")]);
        assert_eq!(
            usulan_untuk_kolom_kosong(&p, &kolom, &daftar(), &spasi).len(),
            2,
            "isian berisi spasi dianggap kosong"
        );
    }

    fn isi(pasangan: &[(&str, &str)]) -> IsiBaris {
        IsiBaris {
            nilai: peta(pasangan),
            hijab: false,
        }
    }

    #[test]
    fn a_queued_edit_is_carried_by_the_queue_so_it_survives_the_row_being_gone() {
        // Halaman ditinggalkan selagi permintaan pertama terbang: sinyal baris dibuang, tetapi tugas
        // yang berjalan masih memegang antrean ini. Suntingan kedua harus ada DI SINI.
        let mut k = KirimBaris::default();
        let pertama = isi(&[("baju", "S")]);
        let kedua = isi(&[("baju", "S"), ("celana", "32")]);
        assert!(k.ubah(pertama.clone()), "tak ada yang berjalan: mulai");
        assert!(!k.ubah(kedua.clone()), "suntingan kedua menunggu");
        assert!(
            k.selesai(pertama),
            "yang pertama selesai dan ada yang menunggu"
        );
        assert_eq!(
            k.terbaru, kedua,
            "yang dikirim berikutnya adalah keadaan TERBARU, dibaca dari antrean, bukan dari sinyal"
        );
        assert!(!k.selesai(kedua), "sesudah itu tak ada lagi yang menunggu");
    }

    #[test]
    fn the_newest_state_waits_in_the_queue_through_a_failure() {
        let mut k = KirimBaris::default();
        assert!(k.ubah(isi(&[("baju", "S")])));
        let terbaru = isi(&[("baju", "S"), ("celana", "32")]);
        assert!(!k.ubah(terbaru.clone()));
        k.gagal("server lambat".to_string(), &IsiBaris::default(), false);
        assert_eq!(
            k.terbaru, terbaru,
            "gagal tak membuang suntingan yang menunggu"
        );
        assert!(
            k.ubah(terbaru),
            "Coba lagi atau suntingan berikutnya memulai permintaan baru"
        );
    }

    #[test]
    fn a_failed_row_is_parked_with_its_newest_state_and_a_new_edit_clears_the_failure() {
        let mut k = KirimBaris::default();
        assert_eq!(
            k.untuk_dititipkan(),
            None,
            "baris yang tak gagal tak dititipkan"
        );
        assert!(k.ubah(isi(&[("baju", "S")])));
        assert!(!k.ubah(isi(&[("baju", "S"), ("celana", "32")])));
        k.gagal("tidak menjawab".to_string(), &IsiBaris::default(), false);
        let t = k.untuk_dititipkan().expect("baris gagal dititipkan");
        assert_eq!(
            t.isi.nilai.len(),
            2,
            "keadaan TERBARU, termasuk suntingan yang mengantre"
        );
        assert_eq!(t.alasan, "tidak menjawab");
        assert!(
            k.ubah(isi(&[("baju", "M")])),
            "suntingan baru memulai permintaan baru"
        );
        assert_eq!(
            k.untuk_dititipkan(),
            None,
            "...dan baris itu tak lagi dianggap gagal"
        );
    }

    #[test]
    fn a_row_may_not_write_while_an_upload_or_a_list_action_runs() {
        assert!(baris_boleh_menulis(false, false));
        assert!(!baris_boleh_menulis(true, false), "unggahan Excel berjalan");
        assert!(
            !baris_boleh_menulis(false, true),
            "aksi tingkat-daftar berjalan"
        );
        assert!(!baris_boleh_menulis(true, true));
    }

    #[test]
    fn a_list_action_waits_for_unsaved_rows_other_actions_and_uploads() {
        for ada_tertunda in [false, true] {
            for sibuk in [false, true] {
                for mengunggah in [false, true] {
                    assert_eq!(
                        aksi_daftar_boleh_mulai(ada_tertunda, sibuk, mengunggah),
                        !ada_tertunda && !sibuk && !mengunggah,
                        "tertunda={ada_tertunda} sibuk={sibuk} mengunggah={mengunggah}"
                    );
                }
            }
        }
    }

    fn titipan(alasan: &str, ukuran: &[(&str, &str)]) -> Titipan {
        Titipan {
            isi: isi(ukuran),
            dasar: IsiBaris::default(),
            dicoba: Vec::new(),
            urutan: 0,
            alasan: alasan.to_string(),
        }
    }

    #[test]
    fn a_parked_edit_comes_back_once_to_the_row_it_belongs_to() {
        let (a, b) = (roster("0200010"), roster("0200020"));
        titip(&a, "111", titipan("server lambat", &[("baju", "L")]));
        assert_eq!(ambil_titipan(&b, "111"), None, "roster lain tak melihatnya");
        assert_eq!(
            ambil_titipan(&a, "222"),
            None,
            "pegawai lain tak melihatnya"
        );
        let kembali = ambil_titipan(&a, "111").expect("dititipkan untuk roster dan pegawai ini");
        assert_eq!(kembali.isi.nilai, peta(&[("baju", "L")]));
        assert_eq!(kembali.alasan, "server lambat");
        assert_eq!(ambil_titipan(&a, "111"), None, "dikembalikan sekali saja");
    }

    #[test]
    fn a_newer_parked_edit_replaces_the_older_one_for_the_same_row() {
        let a = roster("0200010");
        titip(&a, "111", titipan("pertama", &[("baju", "S")]));
        titip(
            &a,
            "111",
            titipan("kedua", &[("baju", "S"), ("celana", "32")]),
        );
        let kembali = ambil_titipan(&a, "111").expect("ada");
        assert_eq!(
            kembali.alasan, "kedua",
            "yang terbaru menang: snapshotnya kumulatif"
        );
        assert_eq!(kembali.isi.nilai.len(), 2);
    }

    /// Seperti pembukaan roster yang membaca data segar: titipan apa pun lebih tua dari pembacaan itu.
    fn ambil_titipan(roster: &KunciRoster, nip: &str) -> Option<Titipan> {
        ambil_titipan_jika_segar(roster, nip, u64::MAX)
    }

    // ---- Pemulihan hanya dari data yang dibaca SESUDAH percobaan kirim terakhir.

    #[test]
    fn a_rebuild_from_data_older_than_the_last_attempt_leaves_the_parked_draft_alone() {
        let a = roster("0200010");
        let mut t = titipan("tidak menjawab", &[("baju", "M")]);
        t.urutan = 10;
        titip(&a, "111", t);
        assert_eq!(
            ambil_titipan_jika_segar(&a, "111", 5),
            None,
            "data dibaca sebelum percobaan terakhir: bangun ulang saat halaman ditinggalkan"
        );
        assert_eq!(
            ambil_titipan_jika_segar(&a, "111", 10),
            None,
            "pembacaan yang bernomor sama bukan SESUDAH percobaan"
        );
        assert_eq!(
            ambil_titipan_jika_segar(&a, "111", 0),
            None,
            "nomor pembacaan yang tak diketahui (0) tak pernah memulihkan"
        );
        assert!(
            ambil_titipan_jika_segar(&a, "111", 11).is_some(),
            "...titipannya masih ada untuk pembukaan roster yang membaca data segar"
        );
        assert_eq!(ambil_titipan(&a, "111"), None, "dan habis sekali dipakai");
    }

    #[test]
    fn each_attempt_takes_a_later_number_and_the_parked_row_carries_the_last_one() {
        let mut k = KirimBaris::baru(isi(&[]));
        assert!(k.ubah(isi(&[("baju", "S")])));
        k.mulai_kirim();
        let pertama = k.urutan;
        assert!(pertama > 0);
        k.gagal("tidak menjawab".to_string(), &isi(&[]), false);
        assert!(k.ubah(isi(&[("baju", "M")])));
        k.mulai_kirim();
        assert!(k.urutan > pertama, "tiap percobaan bernomor lebih besar");
        k.gagal("tidak menjawab".to_string(), &isi(&[]), false);
        assert_eq!(
            k.untuk_dititipkan().expect("gagal").urutan,
            k.urutan,
            "titipan membawa nomor percobaan TERAKHIR"
        );
    }

    #[test]
    fn a_stale_rebuild_does_not_cost_the_attempt_record_a_later_fresh_restore_needs() {
        // Simpan pertama ter-commit (S) tetapi balasannya hilang; pilihan akhir M. Halaman dibangun ulang
        // sekali dari data LAMA (kosong) saat ditinggalkan, lalu dibuka lagi dengan data segar (S).
        let a = roster("0200010");
        let t = gagal_tanpa_jawaban(isi(&[]), isi(&[("baju", "S")]), isi(&[("baju", "M")]));
        let urutan = t.urutan;
        titip(&a, "111", t);
        // Bangun ulang dari data lama (dibaca sebelum percobaan): titipan tak tersentuh.
        assert!(ambil_titipan_jika_segar(&a, "111", urutan - 1).is_none());
        // Pembukaan sungguhan: data segar memuat tulisan tab ini sendiri (S).
        let t = ambil_titipan_jika_segar(&a, "111", urutan + 1).expect("titipan masih ada");
        let p = pulihkan_draf(&isi(&[("baju", "S")]), &t.dasar, &t.dicoba, &t.isi);
        assert_eq!(
            p.isi.nilai,
            peta(&[("baju", "M")]),
            "pilihan akhir ditawarkan lagi"
        );
        assert!(
            p.bentrok.is_empty(),
            "tulisan sendiri bukan perubahan dari tempat lain"
        );
    }

    // ---- Draf yang dikembalikan hanya boleh membawa kolom yang BENAR-BENAR disunting operator.

    #[test]
    fn a_restored_draft_keeps_what_another_tab_saved_in_a_column_it_never_touched() {
        // Tab A menyunting celana (gagal). Tab B menyimpan baju. Draf tab A memuat baju KOSONG.
        let dasar = isi(&[]);
        let draf = isi(&[("celana", "34")]);
        let segar = isi(&[("baju", "L")]);
        let p = pulihkan_draf(&segar, &dasar, &[], &draf);
        assert_eq!(
            p.isi.nilai,
            peta(&[("baju", "L"), ("celana", "34")]),
            "baju dari tab B bertahan, celana dari draf diterapkan"
        );
        assert!(p.bentrok.is_empty());
        assert_ne!(p.isi, segar, "masih ada yang harus dikirim");
    }

    #[test]
    fn a_column_changed_in_both_places_keeps_the_server_value_and_is_reported() {
        let dasar = isi(&[("celana", "32")]);
        let draf = isi(&[("celana", "34"), ("baju", "M")]);
        let segar = isi(&[("celana", "36")]);
        let p = pulihkan_draf(&segar, &dasar, &[], &draf);
        assert_eq!(
            p.isi.nilai,
            peta(&[("celana", "36"), ("baju", "M")]),
            "kolom bentrok memakai nilai server; kolom lain memakai draf"
        );
        assert_eq!(
            p.bentrok,
            vec![Bentrok {
                kolom: "celana".to_string(),
                milik_anda: "34".to_string(),
                di_server: "36".to_string(),
            }],
            "dilaporkan, bukan dimenangkan diam-diam"
        );
    }

    #[test]
    fn a_draft_already_on_the_server_needs_no_retry() {
        // Penyimpanan pertama sebenarnya mendarat (balasannya saja yang terlambat).
        let dasar = isi(&[]);
        let draf = isi(&[("baju", "S"), ("celana", "34")]);
        let segar = isi(&[("baju", "S"), ("celana", "34")]);
        let p = pulihkan_draf(&segar, &dasar, &[], &draf);
        assert_eq!(p.isi, segar, "tak ada yang tersisa untuk dikirim");
        assert!(p.bentrok.is_empty(), "nilai yang sama bukan bentrok");
    }

    #[test]
    fn clearing_a_column_is_an_edit_and_a_clash_when_the_server_moved_on() {
        let dasar = isi(&[("baju", "S")]);
        let dikosongkan = isi(&[]);
        let p = pulihkan_draf(
            &isi(&[("baju", "S"), ("celana", "32")]),
            &dasar,
            &[],
            &dikosongkan,
        );
        assert_eq!(
            p.isi.nilai,
            peta(&[("celana", "32")]),
            "baju dikosongkan sesuai draf; celana dari tab lain bertahan"
        );
        let bentrok = pulihkan_draf(&isi(&[("baju", "L")]), &dasar, &[], &dikosongkan);
        assert_eq!(
            bentrok.isi.nilai,
            peta(&[("baju", "L")]),
            "server sudah mengganti baju: nilainya dipertahankan"
        );
        assert_eq!(bentrok.bentrok.len(), 1);
        assert_eq!(
            bentrok.bentrok[0].milik_anda, "",
            "operator mengosongkannya"
        );
    }

    #[test]
    fn a_hijab_edit_is_applied_on_top_of_the_fresh_sizes() {
        let dasar = isi(&[]);
        let mut draf = isi(&[]);
        draf.hijab = true;
        let p = pulihkan_draf(&isi(&[("baju", "L")]), &dasar, &[], &draf);
        assert!(
            p.isi.hijab,
            "hijab disunting dan server masih seperti semula"
        );
        assert_eq!(p.isi.nilai, peta(&[("baju", "L")]));
        let mut sudah = isi(&[("baju", "L")]);
        sudah.hijab = true;
        let p2 = pulihkan_draf(&sudah, &dasar, &[], &draf);
        assert_eq!(p2.isi, sudah, "sudah sama di server: tak ada yang dikirim");
    }

    #[test]
    fn a_save_that_lands_moves_the_baseline_a_later_failure_is_parked_against() {
        // Suntingan pertama tersimpan, yang kedua gagal: yang pertama sudah di server, jadi bukan lagi
        // "suntingan" ketika draf dikembalikan.
        let awal = isi(&[]);
        let mut k = KirimBaris::baru(awal.clone());
        let pertama = isi(&[("baju", "S")]);
        assert!(k.ubah(pertama.clone()));
        assert_eq!(k.mulai_kirim(), pertama);
        let kedua = isi(&[("baju", "S"), ("celana", "34")]);
        assert!(!k.ubah(kedua.clone()));
        assert!(
            k.selesai(pertama.clone()),
            "yang pertama mendarat; yang kedua menunggu"
        );
        assert!(
            k.dicoba.is_empty(),
            "yang pertama dijawab berhasil: tak ada lagi yang tak pasti"
        );
        assert_eq!(k.mulai_kirim(), kedua);
        k.gagal("server lambat".to_string(), &IsiBaris::default(), false);
        let t = k.untuk_dititipkan().expect("gagal");
        assert_eq!(
            t.dasar, pertama,
            "pembandingnya yang terakhir mendarat, bukan isi awal"
        );
        assert_eq!(t.isi, kedua);
        // Tab lain mengganti baju di sela itu: bukan bentrok, karena baju bukan suntingan draf ini.
        let p = pulihkan_draf(&isi(&[("baju", "L")]), &t.dasar, &t.dicoba, &t.isi);
        assert_eq!(p.isi.nilai, peta(&[("baju", "L"), ("celana", "34")]));
        assert!(p.bentrok.is_empty());
        assert_eq!(KirimBaris::baru(awal.clone()).dasar, awal);
    }

    // ---- Penyimpanan yang hasilnya tak pasti: server meng-commit sebelum menjawab, jadi permintaan yang
    // gagal bisa saja sudah mendarat. Tulisan tab ini sendiri tak boleh dianggap perubahan dari tempat lain.

    /// Satu baris yang menyimpan `dikirim`, lalu menerima suntingan `menyusul` selagi itu berjalan, lalu
    /// gagal tanpa jawaban. Yang dikembalikan adalah yang dititipkan.
    fn gagal_tanpa_jawaban(dasar: IsiBaris, dikirim: IsiBaris, menyusul: IsiBaris) -> Titipan {
        let mut k = KirimBaris::baru(dasar);
        assert!(k.ubah(dikirim.clone()));
        assert_eq!(k.mulai_kirim(), dikirim, "yang berjalan");
        assert!(!k.ubah(menyusul), "mengantre");
        k.gagal("tidak menjawab".to_string(), &IsiBaris::default(), false);
        k.untuk_dititipkan().expect("baris gagal dititipkan")
    }

    #[test]
    fn a_queued_replacement_after_a_committed_write_with_a_failed_response_is_offered_again() {
        // Tanpa ukuran baju: pilih M (disimpan, server SUDAH meng-commit, balasannya tak sampai), lalu L.
        let t = gagal_tanpa_jawaban(isi(&[]), isi(&[("baju", "M")]), isi(&[("baju", "L")]));
        assert_eq!(
            t.dicoba,
            vec![isi(&[("baju", "M")])],
            "yang pernah dicoba dikirim ikut dititipkan"
        );
        let server = isi(&[("baju", "M")]);
        let p = pulihkan_draf(&server, &t.dasar, &t.dicoba, &t.isi);
        assert_eq!(
            p.isi.nilai,
            peta(&[("baju", "L")]),
            "pilihan terakhir ditawarkan lagi"
        );
        assert!(
            p.bentrok.is_empty(),
            "tulisan tab ini sendiri bukan perubahan dari tempat lain"
        );
        assert_ne!(p.isi, server, "masih ada yang harus dikirim");
    }

    #[test]
    fn a_queued_revert_after_a_committed_write_with_a_failed_response_is_offered_again() {
        // Pilih M (ter-commit, balasan tak sampai), lalu kosongkan lagi: pilihan terakhir sama dengan dasar.
        let t = gagal_tanpa_jawaban(isi(&[]), isi(&[("baju", "M")]), isi(&[]));
        assert_eq!(
            t.isi, t.dasar,
            "tanpa catatan percobaan ini tampak seperti tak ada suntingan sama sekali"
        );
        let server = isi(&[("baju", "M")]);
        let p = pulihkan_draf(&server, &t.dasar, &t.dicoba, &t.isi);
        assert!(
            p.isi.nilai.is_empty(),
            "pilihan terakhir (kosong) ditawarkan lagi, bukan M yang tampil tanpa tawaran"
        );
        assert!(p.bentrok.is_empty());
        assert_ne!(p.isi, server, "masih ada yang harus dikirim");
    }

    #[test]
    fn a_value_that_matches_no_attempt_is_still_a_clash_after_an_uncertain_save() {
        let t = gagal_tanpa_jawaban(isi(&[]), isi(&[("baju", "M")]), isi(&[("baju", "L")]));
        // Tab lain menyimpan XL: bukan dasar, bukan yang dicoba tab ini, bukan pilihan terakhir.
        let p = pulihkan_draf(&isi(&[("baju", "XL")]), &t.dasar, &t.dicoba, &t.isi);
        assert_eq!(
            p.isi.nilai,
            peta(&[("baju", "XL")]),
            "nilai server dipertahankan"
        );
        assert_eq!(p.bentrok.len(), 1);
        assert_eq!(
            (
                p.bentrok[0].milik_anda.as_str(),
                p.bentrok[0].di_server.as_str()
            ),
            ("L", "XL")
        );
    }

    #[test]
    fn a_column_this_tab_never_touched_still_follows_the_server_after_an_uncertain_save() {
        let t = gagal_tanpa_jawaban(isi(&[]), isi(&[("baju", "M")]), isi(&[("baju", "L")]));
        let server = isi(&[("baju", "M"), ("celana", "36")]);
        let p = pulihkan_draf(&server, &t.dasar, &t.dicoba, &t.isi);
        assert_eq!(
            p.isi.nilai,
            peta(&[("baju", "L"), ("celana", "36")]),
            "celana dari tab lain bertahan; baju memakai pilihan terakhir"
        );
        assert!(p.bentrok.is_empty());
    }

    #[test]
    fn a_hijab_revert_after_an_uncertain_save_is_offered_again() {
        let mut dikirim = isi(&[]);
        dikirim.hijab = true;
        let t = gagal_tanpa_jawaban(isi(&[]), dikirim.clone(), isi(&[]));
        // Server menyimpan hijab; pilihan terakhir operator: tidak berhijab, sama dengan dasar.
        let p = pulihkan_draf(&dikirim, &t.dasar, &t.dicoba, &t.isi);
        assert!(!p.isi.hijab, "pilihan terakhir ditawarkan lagi");
    }

    #[test]
    fn a_failure_keeps_every_attempt_until_one_is_answered() {
        let mut k = KirimBaris::baru(isi(&[]));
        assert!(k.ubah(isi(&[("baju", "M")])));
        k.mulai_kirim();
        k.gagal("tidak menjawab".to_string(), &IsiBaris::default(), false);
        assert!(k.ubah(isi(&[("baju", "L")])), "suntingan baru memulai lagi");
        k.mulai_kirim();
        assert_eq!(
            k.dicoba,
            vec![isi(&[("baju", "M")]), isi(&[("baju", "L")])],
            "keduanya tak pasti"
        );
        assert!(!k.selesai(isi(&[("baju", "L")])));
        assert!(
            k.dicoba.is_empty(),
            "yang berhasil menimpa seluruh baris, jadi yang lama tak relevan lagi"
        );
    }

    // ---- Penolakan pasti (sebelum commit) bukan bukti tulisan: hanya yang tak pasti yang menutupi bentrok.

    #[test]
    fn only_a_4xx_answer_proves_that_nothing_was_written() {
        use crate::api::AppError;
        for pasti in [
            AppError::Auth("sesi berakhir".to_string()),
            AppError::Forbidden("bukan satker Anda".to_string()),
            AppError::NotFound("tak ditemukan".to_string()),
            AppError::Conflict("berubah".to_string()),
            AppError::Validation(Vec::new()),
        ] {
            assert!(
                ditolak_sebelum_commit(&pasti),
                "{pasti:?} ditolak sebelum commit"
            );
        }
        for tak_pasti in [
            AppError::Server("kesalahan server (500)".to_string()),
            AppError::Network("terputus".to_string()),
            AppError::Parse("badan tak terbaca".to_string()),
            AppError::Unknown("Server tidak menjawab dalam 30 detik".to_string()),
        ] {
            assert!(
                !ditolak_sebelum_commit(&tak_pasti),
                "{tak_pasti:?} bisa sudah tersimpan"
            );
        }
    }

    #[test]
    fn a_rejected_attempt_is_dropped_from_the_record_and_an_unknown_one_is_kept() {
        let mut k = KirimBaris::baru(isi(&[]));
        let tak_pasti = isi(&[("baju", "M")]);
        assert!(k.ubah(tak_pasti.clone()));
        assert_eq!(k.mulai_kirim(), tak_pasti);
        k.gagal("tidak menjawab".to_string(), &tak_pasti, false);
        assert_eq!(
            k.dicoba,
            vec![tak_pasti.clone()],
            "hasilnya tak diketahui: dipertahankan"
        );

        let ditolak = isi(&[("baju", "L")]);
        assert!(k.ubah(ditolak.clone()));
        assert_eq!(k.mulai_kirim(), ditolak);
        k.gagal("ukuran tak valid".to_string(), &ditolak, true);
        assert_eq!(
            k.dicoba,
            vec![tak_pasti],
            "yang ditolak dibuang; yang tak pasti sebelumnya tetap"
        );
    }

    #[test]
    fn a_rejection_does_not_erase_an_earlier_unknown_attempt_with_the_same_content() {
        let mut k = KirimBaris::baru(isi(&[]));
        let sama = isi(&[("baju", "M")]);
        assert!(k.ubah(sama.clone()));
        k.mulai_kirim();
        k.gagal("tidak menjawab".to_string(), &sama, false);
        assert!(k.ubah(sama.clone()));
        k.mulai_kirim();
        k.gagal("ditolak".to_string(), &sama, true);
        assert_eq!(
            k.dicoba,
            vec![sama],
            "isinya sama, tetapi yang pertama tak pasti: tetap tercatat"
        );
    }

    #[test]
    fn a_size_another_tab_saved_is_a_clash_when_this_tabs_attempts_were_all_rejected() {
        // Tab A membuka baris kosong sebelum admin menghapus ukuran sepatu 42 dari master: setiap simpan
        // membawa ukuran basi itu dan ditolak seluruhnya (tak ada sel yang tersimpan).
        let mut k = KirimBaris::baru(isi(&[]));
        for baju in ["M", "L"] {
            let dikirim = isi(&[("sepatu", "42"), ("baju", baju)]);
            assert!(k.ubah(dikirim.clone()));
            assert_eq!(k.mulai_kirim(), dikirim);
            k.gagal(
                "Sepatu: ukuran tak ada dalam daftar".to_string(),
                &dikirim,
                true,
            );
        }
        let t = k.untuk_dititipkan().expect("baris gagal dititipkan");
        assert!(t.dicoba.is_empty(), "tak satu pun mungkin ter-commit");
        // Tab B menyimpan sepatu yang sah dan baju M, yang kebetulan sama dengan salah satu percobaan A.
        let server = isi(&[("sepatu", "41"), ("baju", "M")]);
        let p = pulihkan_draf(&server, &t.dasar, &t.dicoba, &t.isi);
        assert_eq!(
            p.isi.nilai.get("baju").map(String::as_str),
            Some("M"),
            "yang disimpan tab B dipertahankan"
        );
        assert!(
            p.bentrok
                .iter()
                .any(|b| b.kolom == "baju" && b.milik_anda == "L" && b.di_server == "M"),
            "baju L ditolak server, jadi M milik tab lain: bentrok sungguhan, bukan tulisan sendiri"
        );
        // Kebalikannya: bila hasilnya TAK PASTI, M bisa saja tulisan sendiri dan L ditawarkan lagi.
        let mut u = KirimBaris::baru(isi(&[]));
        let m = isi(&[("baju", "M")]);
        assert!(u.ubah(m.clone()));
        u.mulai_kirim();
        assert!(!u.ubah(isi(&[("baju", "L")])));
        u.gagal("tidak menjawab".to_string(), &m, false);
        let tu = u.untuk_dititipkan().expect("gagal");
        let pu = pulihkan_draf(&isi(&[("baju", "M")]), &tu.dasar, &tu.dicoba, &tu.isi);
        assert_eq!(pu.isi.nilai, peta(&[("baju", "L")]));
        assert!(pu.bentrok.is_empty());
    }

    #[test]
    fn the_clash_note_names_the_column_and_both_values() {
        let pakaian = vec![item("baju", "BAJU", None)];
        let teks = catatan_bentrok(
            &[Bentrok {
                kolom: "baju".to_string(),
                milik_anda: "M".to_string(),
                di_server: String::new(),
            }],
            &pakaian,
        );
        assert!(teks.contains("Kolom baju"), "nama kolom: {teks}");
        assert!(teks.contains("(M)") && teks.contains("kosong"), "{teks}");
        assert!(teks.contains("dari tempat lain"), "{teks}");
    }

    #[test]
    fn work_left_outside_any_roster_page_is_visible_to_the_unload_guard() {
        let a = roster("0200010");
        assert!(!ada_pekerjaan_tertinggal());
        titip(&a, "111", titipan("tak menjawab", &[("baju", "S")]));
        assert!(ada_pekerjaan_tertinggal(), "suntingan yang dititipkan");
        ambil_titipan(&a, "111");
        assert!(!ada_pekerjaan_tertinggal(), "diambil: tak ada lagi");
        let terbang = Penerbangan::mulai(a);
        assert!(ada_pekerjaan_tertinggal(), "penyimpanan yang masih terbang");
        drop(terbang);
        assert!(!ada_pekerjaan_tertinggal(), "selesai: tak ada lagi");
    }

    fn roster(satker: &str) -> KunciRoster {
        ("pengajuan".to_string(), satker.to_string())
    }

    #[test]
    fn in_flight_saves_are_counted_per_roster_and_released_on_every_exit() {
        let (a, b) = (roster("0200010"), roster("0200020"));
        assert!(!roster_masih_menyimpan_sekarang(&a));
        let pertama = Penerbangan::mulai(a.clone());
        let kedua = Penerbangan::mulai(a.clone());
        let lain = Penerbangan::mulai(b.clone());
        assert!(roster_masih_menyimpan_sekarang(&a));
        assert!(roster_masih_menyimpan_sekarang(&b));
        drop(pertama);
        assert!(
            roster_masih_menyimpan_sekarang(&a),
            "masih ada satu yang terbang untuk roster ini"
        );
        drop(kedua);
        assert!(
            !roster_masih_menyimpan_sekarang(&a),
            "habis untuk roster ini..."
        );
        assert!(
            roster_masih_menyimpan_sekarang(&b),
            "...tetapi roster lain tak terpengaruh"
        );
        {
            let _sementara = Penerbangan::mulai(a.clone());
            assert!(roster_masih_menyimpan_sekarang(&a));
        }
        assert!(
            !roster_masih_menyimpan_sekarang(&a),
            "keluar dari lingkup (jalan keluar mana pun) melepasnya"
        );
        drop(lain);
        assert!(!roster_masih_menyimpan_sekarang(&b));
    }

    #[test]
    fn a_roster_is_never_held_back_by_another_rosters_saves() {
        let (a, b) = (roster("0200010"), roster("0200020"));
        let _terbang = Penerbangan::mulai(a);
        assert!(
            !roster_masih_menyimpan_sekarang(&b),
            "pemuat roster B tak menunggu penyimpanan roster A"
        );
    }

    #[test]
    fn typing_makes_a_draft_and_typing_back_to_the_original_does_not() {
        let mut j = JejakDraf::dari(peta(&[("nama", "BUDI")]));
        assert!(!j.ketik("nama", "BUDI"), "isi yang sama bukan draf");
        assert!(
            j.ketik("nama", "BUDIA"),
            "berbeda dari yang tersimpan: draf"
        );
        assert!(j.ketik("nama", "BUDIAN"));
        assert!(
            !j.ketik("nama", "BUDI"),
            "diketik kembali ke semula: bukan draf lagi"
        );
    }

    #[test]
    fn a_column_that_was_empty_counts_empty_text_as_unchanged() {
        let mut j = JejakDraf::dari(HashMap::new());
        assert!(
            !j.ketik("nama", ""),
            "kolom tanpa isi tersimpan dan kotak kosong: tak ada yang hilang"
        );
        assert!(j.ketik("nama", "R"));
        assert!(!j.ketik("nama", ""));
    }

    #[test]
    fn drafts_are_tracked_per_column_and_a_commit_clears_all_of_them() {
        let mut j = JejakDraf::dari(HashMap::new());
        assert!(j.ketik("nama", "R"));
        assert!(j.ketik("lain", "X"));
        assert!(j.ketik("nama", ""), "kolom lain masih berdraf");
        let isi = peta(&[("nama", "RINA"), ("lain", "X")]);
        j.komit(&isi);
        assert!(
            j.kotor.is_empty(),
            "isi baris diserahkan ke antrean simpan: tak ada draf tersisa"
        );
        assert!(
            !j.ketik("nama", "RINA"),
            "yang diserahkan jadi pembanding baru"
        );
        assert!(j.ketik("nama", "RINAX"));
    }

    #[test]
    fn a_stored_size_the_master_no_longer_lists_is_still_offered() {
        let ada = vec!["M".to_string(), "L".to_string()];
        assert_eq!(pilihan_kolom(ada.clone(), Some("XXL")), ["XXL", "M", "L"]);
        assert_eq!(pilihan_kolom(ada.clone(), Some("L")), ada, "tak digandakan");
        assert_eq!(pilihan_kolom(ada.clone(), None), ada);
        assert_eq!(pilihan_kolom(ada.clone(), Some("  ")), ada);
    }
    fn orang(nip: &str, nama: &str, jk: &str, jabatan: Option<&str>) -> RosterPegawai {
        RosterPegawai {
            nip: nip.to_string(),
            nama: nama.to_string(),
            jabatan: jabatan.map(str::to_string),
            ..pegawai(jk, &[])
        }
    }

    fn isi_baris(pasangan: &[(&str, &str)], hijab: bool) -> IsiBaris {
        IsiBaris {
            nilai: peta(pasangan),
            hijab,
        }
    }

    #[test]
    fn the_export_has_the_columns_of_the_screen_and_one_row_per_person() {
        let (a, b) = (item("a", "BAJU", None), item("b", "CELANA", None));
        let semua = vec![
            orang("11", "Budi Santoso", "L", Some("Jaksa")),
            orang("22", "Sari Dewi", "P", None),
        ];
        let t = tabel_ekspor("Ukuran", &semua, &[a.clone(), b.clone()], true, "", |nip| {
            Some(match nip {
                "11" => isi_baris(&[("a", "L"), ("b", "32")], false),
                _ => isi_baris(&[("a", "M")], true),
            })
        });
        assert_eq!(
            t.kolom,
            [
                "Nama",
                "NIP",
                "Jabatan",
                "Pangkat",
                &a.judul(),
                &b.judul(),
                "Berhijab"
            ]
        );
        assert_eq!(
            t.baris[0],
            ["Budi Santoso", "11", "Jaksa", "", "L", "32", "—"]
        );
        assert_eq!(t.baris[1], ["Sari Dewi", "22", "", "", "M", "", "Ya"]);
    }

    #[test]
    fn the_export_carries_what_is_on_screen_not_the_stale_server_copy() {
        let mut p = orang("11", "Budi Santoso", "L", None);
        p.ukuran = vec![UkuranPegawaiItem {
            pakaian_id: "a".to_string(),
            ukuran: "M".to_string(),
        }];
        let a = item("a", "BAJU", None);
        // Di server M; di layar operator sudah mengubahnya jadi XL dan belum sempat tersimpan.
        let t = tabel_ekspor("x", &[p], &[a], false, "", |_| {
            Some(isi_baris(&[("a", "XL")], false))
        });
        assert_eq!(t.baris[0][4], "XL");
    }

    #[test]
    fn a_search_narrows_the_export_the_same_way_it_narrows_the_screen() {
        let semua = vec![
            orang("11", "Budi Santoso", "L", Some("Jaksa")),
            orang("22", "Sari Dewi", "P", Some("Analis")),
            orang("33", "Budi Hartono", "L", None),
        ];
        let baca = |_: &str| Some(isi_baris(&[], false));
        let a = item("a", "BAJU", None);
        let semua_baris = tabel_ekspor("x", &semua, &[a.clone()], false, "", baca);
        let budi = tabel_ekspor("x", &semua, &[a.clone()], false, "budi", baca);
        let analis = tabel_ekspor("x", &semua, &[a.clone()], false, "ANALIS", baca);
        let tak_ada = tabel_ekspor("x", &semua, &[a], false, "zzz", baca);
        assert_eq!(semua_baris.baris.len(), 3);
        assert_eq!(budi.baris.len(), 2);
        assert!(budi.baris.iter().all(|b| b[0].starts_with("Budi")));
        assert_eq!(analis.baris.len(), 1);
        assert!(tak_ada.baris.is_empty());
    }

    #[test]
    fn the_hijab_column_follows_the_screen_and_is_a_dash_for_men() {
        let semua = vec![
            orang("11", "Budi", "L", None),
            orang("22", "Sari", "P", None),
        ];
        let a = item("a", "BAJU", None);
        let dengan = tabel_ekspor("x", &semua, &[a.clone()], true, "", |_| {
            Some(isi_baris(&[], true))
        });
        assert_eq!(dengan.kolom.last().map(String::as_str), Some("Berhijab"));
        assert_eq!(
            dengan.baris[0].last().map(String::as_str),
            Some("—"),
            "pria: layar menampilkan tanda tak berlaku, bukan sel kosong, walau hijab=true"
        );
        assert_eq!(dengan.baris[1].last().map(String::as_str), Some("Ya"));
        let tidak = tabel_ekspor("x", &semua, &[a.clone()], true, "", |_| {
            Some(isi_baris(&[], false))
        });
        assert_eq!(tidak.baris[1].last().map(String::as_str), Some("Tidak"));
        let tanpa = tabel_ekspor("x", &semua, &[a], false, "", |_| Some(isi_baris(&[], true)));
        assert!(!tanpa.kolom.iter().any(|k| k == "Berhijab"));
        assert_eq!(tanpa.baris[0].len(), tanpa.kolom.len());
    }

    #[test]
    fn the_hijab_column_exists_only_for_someone_who_can_fill_and_only_with_women_listed() {
        let pria = vec![orang("11", "Budi", "L", None)];
        let campur = vec![
            orang("11", "Budi", "L", None),
            orang("22", "Sari", "p", None),
        ];
        assert!(
            ada_kolom_hijab(true, &hijab_ada(), &campur),
            "bisa mengisi dan ada perempuan"
        );
        assert!(
            !ada_kolom_hijab(false, &hijab_ada(), &campur),
            "pembaca tak melihat kolomnya, jadi ekspor pun tidak"
        );
        assert!(
            !ada_kolom_hijab(true, &hijab_ada(), &pria),
            "tanpa perempuan tak ada kolomnya"
        );
        assert!(!ada_kolom_hijab(true, &hijab_ada(), &[]));
    }

    #[test]
    fn a_garment_that_does_not_apply_is_a_dash_not_a_size_still_to_collect() {
        let baju = item("a", "BAJU", None);
        let rok = item("b", "ROK", Some("P"));
        let semua = vec![
            orang("11", "Budi", "L", None),
            orang("22", "Sari", "P", None),
        ];
        // Server dan layar sama-sama menyimpan "M" untuk rok milik Budi (data lama): tak berlaku, jadi
        // tak boleh bocor ke berkas.
        let t = tabel_ekspor("x", &semua, &[baju, rok], false, "", |nip| {
            Some(match nip {
                "11" => isi_baris(&[("a", "L"), ("b", "M")], false),
                _ => isi_baris(&[("a", "S")], false),
            })
        });
        assert_eq!(
            t.baris[0][5], "—",
            "Budi: rok tidak berlaku, sama seperti di layar"
        );
        assert_eq!(
            t.baris[1][5], "",
            "Sari: rok berlaku tetapi belum diisi, itu kosong"
        );
        assert_ne!(t.baris[0][5], t.baris[1][5], "dua keadaan yang berbeda");
    }

    fn dikeluarkan(nip: &str, nama: &str, jk: &str) -> RosterPegawai {
        RosterPegawai {
            dikeluarkan: true,
            ..orang(nip, nama, jk, Some("Analis"))
        }
    }

    #[test]
    fn a_search_that_finds_only_an_excluded_person_still_exports_that_person() {
        let a = item("a", "BAJU", None);
        let semua = vec![
            orang("11", "Budi Santoso", "L", None),
            dikeluarkan("33", "Nurul Hidayah", "P"),
        ];
        let baca = |nip: &str| (nip == "11").then(|| isi_baris(&[("a", "L")], false));
        let t = tabel_ekspor("x", &semua, &[a], true, "nurul", baca);
        assert_eq!(
            t.baris.len(),
            1,
            "yang dihitung dan ditampilkan di layar ikut diekspor"
        );
        assert_eq!(t.kolom.last().map(String::as_str), Some("Status"));
        assert_eq!(
            t.baris[0],
            ["Nurul Hidayah", "33", "Analis", "", "—", "—", "Dikeluarkan"]
        );
    }

    #[test]
    fn a_search_that_finds_both_lists_the_active_first_and_marks_each() {
        let a = item("a", "BAJU", None);
        let semua = vec![
            dikeluarkan("33", "Sari Santoso", "P"),
            orang("11", "Budi Santoso", "L", None),
            orang("22", "Dewi Lestari", "P", None),
        ];
        let baca = |nip: &str| (nip != "33").then(|| isi_baris(&[("a", "L")], false));
        let t = tabel_ekspor("x", &semua, &[a], false, "santoso", baca);
        assert_eq!(t.baris.len(), 2);
        // Urutan layar: tabel pegawai aktif dulu, daftar dikeluarkan di bawahnya.
        assert_eq!(t.baris[0][0], "Budi Santoso");
        assert_eq!(t.baris[0].last().map(String::as_str), Some("Aktif"));
        assert_eq!(t.baris[1][0], "Sari Santoso");
        assert_eq!(t.baris[1].last().map(String::as_str), Some("Dikeluarkan"));
        assert!(
            t.baris.iter().all(|b| b.len() == t.kolom.len()),
            "setiap baris selebar kepalanya"
        );
    }

    #[test]
    fn the_status_column_depends_on_the_roster_not_on_the_search() {
        let a = item("a", "BAJU", None);
        let ada_keluar = vec![
            orang("11", "Budi", "L", None),
            dikeluarkan("33", "Nurul", "P"),
        ];
        let tanpa_keluar = vec![orang("11", "Budi", "L", None)];
        let baca = |_: &str| Some(isi_baris(&[], false));
        // Pencarian yang hanya menemukan Budi tetap membawa kolom Status: bentuk berkas tak berubah
        // menurut kata kuncinya.
        let budi = tabel_ekspor("x", &ada_keluar, &[a.clone()], false, "budi", baca);
        assert_eq!(budi.kolom.last().map(String::as_str), Some("Status"));
        assert_eq!(budi.baris[0].last().map(String::as_str), Some("Aktif"));
        // Tanpa yang dikeluarkan, kolomnya tak ada (ratusan baris "Aktif" hanya noise).
        let polos = tabel_ekspor("x", &tanpa_keluar, &[a], false, "", baca);
        assert!(!polos.kolom.iter().any(|k| k == "Status"));
        assert_eq!(polos.baris[0].len(), polos.kolom.len());
    }

    #[test]
    fn only_someone_who_can_see_the_excluded_list_gets_it_in_the_file() {
        let aktif = vec![orang("11", "Budi", "L", None)];
        let keluar = vec![dikeluarkan("33", "Nurul", "P")];
        let nip = |v: &[RosterPegawai]| v.iter().map(|p| p.nip.clone()).collect::<Vec<_>>();
        assert_eq!(
            nip(&bahan_ekspor(&aktif, &keluar, true, &hijab_ada()).0),
            ["11", "33"],
            "penyunting: aktif dulu, lalu yang dikeluarkan"
        );
        assert_eq!(
            nip(&bahan_ekspor(&aktif, &keluar, false, &hijab_ada()).0),
            ["11"],
            "pembaca tak melihat daftar itu di layar, jadi tak menerimanya"
        );
    }

    #[test]
    fn the_hijab_column_follows_the_screen_table_not_the_excluded_list() {
        let keluar = vec![dikeluarkan("33", "Nurul", "P")];
        let hanya_pria = vec![orang("11", "Budi", "L", None)];
        assert!(
            !bahan_ekspor(&hanya_pria, &keluar, true, &hijab_ada()).1,
            "satu-satunya perempuan dikeluarkan: tabel di layar tak punya kolomnya"
        );
        let campur = vec![
            orang("11", "Budi", "L", None),
            orang("22", "Sari", "P", None),
        ];
        assert!(bahan_ekspor(&campur, &keluar, true, &hijab_ada()).1);
    }

    fn nama_baris(t: &TabelEkspor) -> Vec<String> {
        t.baris.iter().map(|b| b[0].clone()).collect()
    }

    #[test]
    fn the_status_word_finds_the_people_the_status_column_names() {
        let a = item("a", "BAJU", None);
        let semua = vec![
            orang("11", "Budi Santoso", "L", None),
            dikeluarkan("33", "Nurul Hidayah", "P"),
        ];
        let baca = |nip: &str| (nip == "11").then(|| isi_baris(&[], false));
        let cari = |kueri: &str| {
            nama_baris(&tabel_ekspor(
                "x",
                &semua,
                std::slice::from_ref(&a),
                false,
                kueri,
                baca,
            ))
        };
        assert_eq!(cari("dikeluarkan"), ["Nurul Hidayah"]);
        assert_eq!(
            cari("DIKELUARKAN"),
            ["Nurul Hidayah"],
            "huruf besar tak dibedakan"
        );
        assert_eq!(cari("aktif"), ["Budi Santoso"]);
        assert_eq!(
            cari("nurul dikeluarkan"),
            ["Nurul Hidayah"],
            "setiap kata harus ada"
        );
        assert!(cari("budi dikeluarkan").is_empty());
    }

    #[test]
    fn the_status_is_searched_only_while_the_status_column_is_shown() {
        let a = item("a", "BAJU", None);
        let budi = orang("11", "Budi Santoso", "L", None);
        let baca = |_: &str| Some(isi_baris(&[], false));
        // Roster tanpa yang dikeluarkan: tak ada kolom Status, jadi "aktif" tak mengenali siapa pun.
        let polos = tabel_ekspor(
            "x",
            std::slice::from_ref(&budi),
            std::slice::from_ref(&a),
            false,
            "aktif",
            baca,
        );
        assert!(polos.baris.is_empty());
        // Pembaca tak menerima daftar yang dikeluarkan (lihat `bahan_ekspor`): kolomnya tak ada pula.
        let (untuk_pembaca, _) = bahan_ekspor(
            &[budi],
            &[dikeluarkan("33", "Nurul", "P")],
            false,
            &hijab_ada(),
        );
        let pembaca = tabel_ekspor(
            "x",
            &untuk_pembaca,
            std::slice::from_ref(&a),
            false,
            "aktif",
            baca,
        );
        assert!(pembaca.baris.is_empty());
    }

    #[test]
    fn the_status_word_is_in_the_search_text_only_when_asked_for() {
        let nurul = dikeluarkan("33", "Nurul Hidayah", "P");
        let budi = orang("11", "Budi Santoso", "L", None);
        assert!(bahan_pegawai(&nurul, true).ends_with("dikeluarkan"));
        assert!(bahan_pegawai(&budi, true).ends_with("aktif"));
        assert!(!bahan_pegawai(&nurul, false).contains("dikeluarkan"));
        assert!(!bahan_pegawai(&budi, false).contains("aktif"));
    }

    #[test]
    fn the_status_is_searched_only_while_the_status_column_exists() {
        assert!(status_ikut_dicari(true, 1));
        assert!(
            !status_ikut_dicari(true, 0),
            "tak ada yang dikeluarkan: tak ada kolom Status"
        );
        assert!(
            !status_ikut_dicari(false, 3),
            "pembaca tak melihat daftar yang dikeluarkan"
        );
    }

    #[test]
    fn a_status_query_gives_the_same_rows_on_screen_and_in_the_file() {
        let a = item("a", "BAJU", None);
        let aktif = vec![
            orang("11", "Budi Santoso", "L", None),
            orang("22", "Sari Dewi", "P", None),
        ];
        let keluar = vec![dikeluarkan("33", "Nurul Hidayah", "P")];
        let baca = |nip: &str| (nip != "33").then(|| isi_baris(&[], false));
        for dapat_diubah in [true, false] {
            let dicari = status_ikut_dicari(dapat_diubah, keluar.len());
            let (untuk_berkas, _) = bahan_ekspor(&aktif, &keluar, dapat_diubah, &hijab_ada());
            for kueri in [
                "",
                "dikeluarkan",
                "aktif",
                "nurul dikeluarkan",
                "budi aktif",
                "budi dikeluarkan",
                "zzz",
            ] {
                let kata = search_terms(kueri);
                // Layar: tabel pegawai aktif, lalu daftar yang dikeluarkan bila tampil; ditapis oleh
                // penyaring yang sama yang menghitung dan menyembunyikan baris.
                let layar: Vec<String> = aktif
                    .iter()
                    .chain(keluar.iter().filter(|_| dapat_diubah))
                    .filter(|p| matches_all(&bahan_pegawai(p, dicari), &kata))
                    .map(|p| p.nama.clone())
                    .collect();
                let berkas = nama_baris(&tabel_ekspor(
                    "x",
                    &untuk_berkas,
                    std::slice::from_ref(&a),
                    false,
                    kueri,
                    baca,
                ));
                assert_eq!(
                    layar, berkas,
                    "dapat_diubah={dapat_diubah}, kueri={kueri:?}"
                );
            }
        }
    }

    #[test]
    fn a_person_without_a_live_row_is_exported_from_the_server_not_dropped() {
        let mut p = orang("11", "Budi Santoso", "L", None);
        p.ukuran = vec![UkuranPegawaiItem {
            pakaian_id: "a".to_string(),
            ukuran: "M".to_string(),
        }];
        let a = item("a", "BAJU", None);
        let t = tabel_ekspor("x", &[p], &[a], false, "", |_| None);
        assert_eq!(t.baris.len(), 1);
        assert_eq!(t.baris[0][4], "M");
    }
}
