//! Pertukaran kunci TLS antar-layanan memakai hibrida pasca-kuantum (X25519 + ML-KEM-768) bila
//! kedua ujung mendukungnya, dan tetap tersambung ke ujung yang belum (ADR 0005).
//!
//! Alasannya "panen sekarang, buka nanti": lalu lintas yang direkam hari ini bisa dibuka komputer
//! kuantum kelak bila kunci sesinya hanya dipertukarkan dengan kurva eliptik. Itu hanya bisa dicegah
//! pada pertukaran kuncinya, dan hibrida X25519MLKEM768 sudah ada di penyedia `aws-lc-rs` yang
//! dipasang `ensure_crypto_provider()` di setiap layanan.
//!
//! Yang diuji bukan "pustaka mendukungnya", melainkan KONFIGURASI KITA: konfigurasi bawaan yang
//! dipakai layanan (penyedia proses, tanpa pengaturan kelompok kunci) memilih hibrida. Bila suatu hari
//! penyedia diganti ke `ring` (yang belum punya hibrida) atau urutan kelompok diubah, tes ini merah
//! sebelum lalu lintas diam-diam turun ke kurva biasa.

#![cfg(feature = "grpc")]

use std::sync::Arc;

use rcgen::{CertificateParams, KeyPair};
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::pki_types::{PrivateKeyDer, ServerName};
use rustls::{
    ClientConfig, ClientConnection, NamedGroup, RootCertStore, ServerConfig, ServerConnection,
};

fn sertifikat() -> (
    rustls::pki_types::CertificateDer<'static>,
    PrivateKeyDer<'static>,
) {
    let key = KeyPair::generate().expect("kunci");
    let params = CertificateParams::new(vec!["localhost".to_string()]).expect("SAN");
    let cert = params.self_signed(&key).expect("sertifikat");
    let der = cert.der().clone();
    let kunci = PrivateKeyDer::try_from(key.serialize_der()).expect("kunci DER");
    (der, kunci)
}

/// Jabat tangan penuh dalam memori. Mengembalikan kelompok kunci yang dipilih sisi klien dan server.
fn jabat_tangan(client: Arc<ClientConfig>, server: Arc<ServerConfig>) -> (NamedGroup, NamedGroup) {
    let mut c =
        ClientConnection::new(client, ServerName::try_from("localhost").unwrap()).expect("klien");
    let mut s = ServerConnection::new(server).expect("server");
    for _ in 0..20 {
        for (dari, ke) in [(0, 1), (1, 0)] {
            let mut buf = Vec::new();
            if dari == 0 {
                while c.wants_write() {
                    c.write_tls(&mut buf).unwrap();
                }
                if !buf.is_empty() {
                    s.read_tls(&mut &buf[..]).unwrap();
                    s.process_new_packets().expect("server memproses");
                }
            } else {
                while s.wants_write() {
                    s.write_tls(&mut buf).unwrap();
                }
                if !buf.is_empty() {
                    c.read_tls(&mut &buf[..]).unwrap();
                    c.process_new_packets().expect("klien memproses");
                }
            }
            let _ = ke;
        }
        if !c.is_handshaking() && !s.is_handshaking() {
            break;
        }
    }
    assert!(
        !c.is_handshaking() && !s.is_handshaking(),
        "jabat tangan tak selesai"
    );
    (
        c.negotiated_key_exchange_group()
            .expect("kelompok klien")
            .name(),
        s.negotiated_key_exchange_group()
            .expect("kelompok server")
            .name(),
    )
}

fn konfigurasi(
    penyedia_klien: Option<Arc<CryptoProvider>>,
) -> (Arc<ClientConfig>, Arc<ServerConfig>) {
    let (cert, kunci) = sertifikat();
    let mut akar = RootCertStore::empty();
    akar.add(cert.clone()).expect("akar");
    // Sisi server: persis yang dipakai layanan (penyedia proses).
    let server = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert], kunci)
        .expect("server");
    let klien = match penyedia_klien {
        None => ClientConfig::builder()
            .with_root_certificates(akar)
            .with_no_client_auth(),
        Some(p) => ClientConfig::builder_with_provider(p)
            .with_safe_default_protocol_versions()
            .expect("versi")
            .with_root_certificates(akar)
            .with_no_client_auth(),
    };
    (Arc::new(klien), Arc::new(server))
}

#[test]
fn the_default_configuration_services_use_negotiates_the_hybrid_group() {
    lib_backend::grpc::ensure_crypto_provider();
    let (klien, server) = konfigurasi(None);
    let (sisi_klien, sisi_server) = jabat_tangan(klien, server);
    assert_eq!(sisi_klien, NamedGroup::X25519MLKEM768, "klien");
    assert_eq!(sisi_server, NamedGroup::X25519MLKEM768, "server");
}

#[test]
fn a_peer_without_the_hybrid_group_still_connects_with_plain_x25519() {
    lib_backend::grpc::ensure_crypto_provider();
    // Klien lama: hanya X25519. Server kita tak boleh menolaknya (rilis bertahap, perangkat lain).
    let mut penyedia = aws_lc_rs::default_provider();
    penyedia.kx_groups = vec![aws_lc_rs::kx_group::X25519];
    let (klien, server) = konfigurasi(Some(Arc::new(penyedia)));
    let (sisi_klien, sisi_server) = jabat_tangan(klien, server);
    assert_eq!(sisi_klien, NamedGroup::X25519);
    assert_eq!(sisi_server, NamedGroup::X25519);
}
