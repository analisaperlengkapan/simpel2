# ADR-0005: Peralihan Bertahap ke Kriptografi Pasca-Kuantum

- **Status**: Accepted (tahap 0 dikerjakan; tahap 1 dan seterusnya menunggu pemilik masing-masing)
- **Date**: 2026-12-14
- **Deciders**: SIMPEL Perlengkapan
- **Technical context**: permintaan pemilik sistem untuk "mulai" beralih ke post-kuantum; kajian awal 2026-12-07

## Konteks

Komputer kuantum yang cukup besar memecahkan kriptografi kunci publik yang kita pakai hari ini
(pertukaran kunci kurva eliptik, RSA, ECDSA, EdDSA) dengan algoritma Shor. Dua ancaman berbeda sifatnya:

- **Panen sekarang, buka nanti (HNDL).** Lalu lintas yang direkam hari ini dapat dibuka kelak bila
  kunci sesinya hanya dipertukarkan dengan kurva eliptik. Obatnya hanya satu: pertukaran kunci
  hibrida (klasik + ML-KEM) **sebelum** rekaman dibuat. Ini yang mendesak.
- **Pemalsuan tanda tangan.** Tanda tangan hanya bisa dipalsukan saat komputernya ada; tak ada
  "rekam dulu". Peralihannya lebih lambat dan lebih mahal (tanda tangan ML-DSA ±3,3 KB membengkakkan
  JWT dan sertifikat), jadi dikerjakan belakangan.

Kriptografi simetris dan hash (AES-GCM, ChaCha20-Poly1305, SHA-2/3, HMAC, Argon2, TOTP, Shamir) tidak
rentan terhadap Shor dan **tidak diganti**.

Rujukan yang menentukan jadwal (dikutip dari sumber utama saat kajian 2026-12-07; periksa ulang sebelum
dijadikan dasar dokumen resmi): NIST IR 8547 (final 2026-10-27) menandai ECDSA, EdDSA, dan RSA
*deprecated* setelah 2030 dan *disallowed* setelah 2035. Perkiraan kapan mesin kuantum yang relevan
ada adalah sumber sekunder dan tidak dijadikan dasar keputusan ini.

## Inventaris (diukur, bukan diasumsikan)

| Lapisan | Algoritma sekarang | Rentan Shor | Risiko HNDL | Keadaan |
|---|---|---|---|---|
| TLS antar-layanan di kode kita (gRPC mTLS, klien HTTP: `rustls` 0.23.46 + `aws-lc-rs`) | X25519 **+ ML-KEM-768 (X25519MLKEM768)** | tidak, untuk pertukaran kunci | **tertutup** | Sudah hibrida. Dibuktikan dan dikunci oleh `lib/backend/tests/kripto_pasca_kuantum.rs`; diganti ke `ring` ⇒ tes merah (mutan dijalankan). Ujung yang belum mendukung tetap tersambung dengan X25519. |
| mTLS mesh (Istio **1.18.2**, Envoy sidecar) | ECDHE klasik | ya | **terbuka** | Istio 1.18 sudah lewat masa dukungnya dan Envoy-nya tak punya hibrida ML-KEM. Perlu pembaruan Istio; versi pertama yang membawa X25519MLKEM768 harus dipastikan dari catatan rilisnya, bukan diasumsikan. |
| TLS publik (pengguna ke peramban) | tidak diketahui | ya | **tidak diketahui** | Dihentikan di perangkat depan milik pihak lain (bukan di cluster), jadi di luar kendali kita. Perlu ditanyakan. Pengujian dari sini tidak mungkin: `openssl` lokal 3.0.13 belum bisa meminta ML-KEM. |
| JWT | HS256 (`lib-backend`), EdDSA (authenc `enhanced.rs`) | EdDSA ya, HS256 tidak | tidak ada | Tanda tangan: tahap akhir. |
| WebAuthn, sertifikat DigiCert, tanda tangan image (cosign keyless) | ECDSA/RSA | ya | tidak ada | Mengikuti ekosistem; di luar kendali kita sampai penerbit mendukung. |
| Cadangan (Velero + MinIO) dan rahasia di Secreton | simetris (kunci dibungkus) | bergantung pembungkus kunci | **perlu diperiksa** | Bila kunci data dibungkus RSA/ECC, cadangan yang bocor hari ini bisa dibuka kelak. Belum diperiksa. |
| Crate PQ yang sudah ada (`ml-kem`, `ml-dsa`, `pqcrypto-falcon`) | ML-KEM, ML-DSA, Falcon | tidak | — | Hanya di fitur `quantum` authenc dan di `secreton-crypto`; tak ada di jalur produksi. `pqcrypto-falcon` memakai kode C dari PQClean tanpa padanan murni-Rust. |

## Keputusan

1. **Bertahap, bukan sekaligus.** Urutan menurut ancaman: pertukaran kunci (HNDL) dulu, tanda tangan
   belakangan, simetris tidak disentuh.
2. **Tahap 0 (PR ini): kunci yang sudah baik.** Tes yang gagal bila TLS layanan kita turun dari hibrida
   ke X25519, dan tes bahwa ujung tanpa hibrida tetap tersambung. Tanpa ini, perubahan penyedia atau
   urutan kelompok kunci yang tampak sepele menurunkan keamanan tanpa ada yang tahu.
3. **Tahap 1: mesh dan tepi.** Perbarui Istio ke versi yang terbukti membawa X25519MLKEM768 dan ukur
   dengan jabat tangan nyata; tanyakan pemilik perangkat depan soal TLS publik. Pembaruan Istio adalah
   pekerjaan infra tersendiri (Helm, staging dulu), bukan bagian dari PR kode.
4. **Tahap 2: cadangan.** Periksa pembungkus kunci Velero/MinIO dan Secreton; bila RSA/ECC, jadwalkan
   penggantian atau pembungkusan hibrida.
5. **Tahap 3: kelincahan kripto.** Format yang kita simpan atau kirim harus menyebut algoritmanya
   (`alg`), supaya penggantian tak memerlukan migrasi data. JWT sudah membawa `alg`.
6. **Tahap 4: tanda tangan.** ML-DSA untuk JWT/dokumen setelah standar dan pustaka klien (peramban,
   WebAuthn, DigiCert) siap; ukurannya diuji dulu terhadap batas header HTTP dan penyimpanan token.
7. **Nasib `pqcrypto-falcon`.** Falcon (FN-DSA) memakai kode C dan status standarnya belum saya periksa ulang;
   usul: hapus bersama fitur `quantum` yang tak terpakai, kecuali ada pemakai nyata. Menunggu
   keputusan pemilik sistem.

## Konsekuensi

- Tidak ada perubahan perilaku produksi dari tahap 0; ia hanya mengunci apa yang sudah benar.
- Hibrida menambah ±1,1 KB pada jabat tangan TLS (kunci ML-KEM-768); diabaikan untuk gRPC berumur panjang,
  terukur untuk koneksi pendek. Dipantau lewat metrik TLS yang ada, tidak dioptimasi sebelum terukur.
- Hal yang **tidak** dijanjikan: bahwa seluruh sistem aman terhadap komputer kuantum. Tahap 1 dan 2 adalah
  yang menutup jalur HNDL sisanya, dan keduanya bergantung pada pihak di luar kode ini.
