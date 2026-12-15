//! Masa berlaku sebuah peran: permanen atau sementara, dan sampai kapan.
//!
//! Murni (tanpa peramban) supaya aturan tampilannya teruji. Waktu ditampilkan dalam WIB karena
//! batas peran sementara ditetapkan pada 23.59 WIB (akhir hari kerja di Jakarta), bukan UTC.

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, TimeZone, Utc};

/// WIB = UTC+7.
fn wib() -> FixedOffset {
    FixedOffset::east_opt(7 * 3600).expect("UTC+7 sah")
}

/// Keadaan satu peran pada seorang pengguna.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MasaPeran {
    /// Tak ada catatan peran ini untuk pengguna.
    TidakAda,
    /// Berlaku selamanya sampai dicabut.
    Permanen,
    /// Berlaku sekarang dan berakhir pada batas tertentu.
    Sementara { sampai: String, sisa_hari: i64 },
    /// Sudah dijadwalkan tetapi belum mulai.
    Terjadwal {
        mulai: String,
        sampai: Option<String>,
    },
    /// Pernah berlaku dan sudah berakhir.
    Berakhir { pada: String },
}

impl MasaPeran {
    /// Teks ringkas untuk lencana.
    pub fn label(&self) -> String {
        match self {
            Self::TidakAda => "Belum ditetapkan".to_string(),
            Self::Permanen => "Permanen".to_string(),
            Self::Sementara { sampai, sisa_hari } => {
                format!("Sementara · sampai {sampai} ({})", sisa_teks(*sisa_hari))
            }
            Self::Terjadwal { mulai, sampai } => match sampai {
                Some(s) => format!("Terjadwal · {mulai} sampai {s}"),
                None => format!("Terjadwal · mulai {mulai}"),
            },
            Self::Berakhir { pada } => format!("Berakhir · {pada}"),
        }
    }

    /// Peran berlaku sekarang (permanen atau sementara yang belum habis).
    pub fn berlaku(&self) -> bool {
        matches!(self, Self::Permanen | Self::Sementara { .. })
    }
}

fn sisa_teks(sisa_hari: i64) -> String {
    match sisa_hari {
        i64::MIN..=0 => "berakhir hari ini".to_string(),
        1 => "tersisa 1 hari".to_string(),
        n => format!("tersisa {n} hari"),
    }
}

const BULAN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
];

/// "31 Des 2026 23.59 WIB"
pub fn tampil_waktu(t: &DateTime<FixedOffset>) -> String {
    format!(
        "{} {} {} {:02}.{:02} WIB",
        t.day(),
        BULAN[t.month0() as usize],
        t.year(),
        chrono::Timelike::hour(t),
        chrono::Timelike::minute(t),
    )
}

fn urai(s: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|t| t.with_timezone(&wib()))
}

/// Turunkan masa berlaku dari catatan server (`valid_from`, `valid_until`, `active`) pada `sekarang`.
pub fn masa_dari_catatan(
    valid_from: Option<&str>,
    valid_until: Option<&str>,
    active: bool,
    sekarang: DateTime<Utc>,
) -> MasaPeran {
    let dari = valid_from.and_then(urai);
    let sampai = valid_until.and_then(urai);
    let sekarang_wib = sekarang.with_timezone(&wib());

    if let Some(d) = dari.filter(|d| *d > sekarang_wib) {
        return MasaPeran::Terjadwal {
            mulai: tampil_waktu(&d),
            sampai: sampai.as_ref().map(tampil_waktu),
        };
    }
    match sampai {
        None if active => MasaPeran::Permanen,
        None => MasaPeran::TidakAda,
        Some(s) if s <= sekarang_wib => MasaPeran::Berakhir {
            pada: tampil_waktu(&s),
        },
        Some(s) => MasaPeran::Sementara {
            sampai: tampil_waktu(&s),
            // Dihitung per hari kalender WIB: "tersisa 1 hari" sampai pukul 23.59 besok, bukan 24 jam.
            sisa_hari: (s.date_naive() - sekarang_wib.date_naive()).num_days(),
        },
    }
}

/// Batas peran sementara dari tanggal yang dipilih (`YYYY-MM-DD`): akhir hari itu, 23.59.59 WIB,
/// dalam RFC 3339 untuk server. `None` bila tanggal tak sah atau sudah lewat (hari ini boleh).
pub fn batas_dari_tanggal(tanggal: &str, sekarang: DateTime<Utc>) -> Option<String> {
    let hari = NaiveDate::parse_from_str(tanggal.trim(), "%Y-%m-%d").ok()?;
    let batas = wib()
        .from_local_datetime(&hari.and_hms_opt(23, 59, 59)?)
        .single()?;
    (batas > sekarang.with_timezone(&wib())).then(|| batas.to_rfc3339())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn a_grant_with_no_end_is_permanent_and_one_that_is_not_in_force_is_absent() {
        let skrg = utc("2026-12-14T03:00:00Z");
        assert_eq!(
            masa_dari_catatan(None, None, true, skrg),
            MasaPeran::Permanen
        );
        assert_eq!(
            masa_dari_catatan(None, None, false, skrg),
            MasaPeran::TidakAda
        );
        assert_eq!(MasaPeran::Permanen.label(), "Permanen");
    }

    #[test]
    fn a_temporary_grant_shows_its_end_in_wib_and_the_calendar_days_left() {
        // 31 Des 2026 23.59 WIB = 16.59 UTC.
        let masa = masa_dari_catatan(
            None,
            Some("2026-12-31T16:59:59Z"),
            true,
            utc("2026-12-14T03:00:00Z"),
        );
        assert_eq!(
            masa,
            MasaPeran::Sementara {
                sampai: "31 Des 2026 23.59 WIB".to_string(),
                sisa_hari: 17
            }
        );
        assert_eq!(
            masa.label(),
            "Sementara · sampai 31 Des 2026 23.59 WIB (tersisa 17 hari)"
        );
        assert!(masa.berlaku());
    }

    #[test]
    fn the_last_day_says_ends_today_and_the_day_before_says_one_day() {
        let akhir = Some("2026-12-31T16:59:59Z");
        let hari_ini = masa_dari_catatan(None, akhir, true, utc("2026-12-31T05:00:00Z"));
        assert!(
            hari_ini.label().ends_with("(berakhir hari ini)"),
            "{}",
            hari_ini.label()
        );
        let kemarin = masa_dari_catatan(None, akhir, true, utc("2026-12-30T05:00:00Z"));
        assert!(
            kemarin.label().ends_with("(tersisa 1 hari)"),
            "{}",
            kemarin.label()
        );
    }

    #[test]
    fn a_lapsed_grant_is_over_and_a_future_one_is_scheduled() {
        let skrg = utc("2027-01-02T03:00:00Z");
        let lewat = masa_dari_catatan(None, Some("2026-12-31T16:59:59Z"), false, skrg);
        assert_eq!(
            lewat,
            MasaPeran::Berakhir {
                pada: "31 Des 2026 23.59 WIB".to_string()
            }
        );
        assert!(!lewat.berlaku());
        let nanti = masa_dari_catatan(
            Some("2027-02-01T00:00:00Z"),
            Some("2027-03-01T00:00:00Z"),
            false,
            skrg,
        );
        assert_eq!(
            nanti.label(),
            "Terjadwal · 1 Feb 2027 07.00 WIB sampai 1 Mar 2027 07.00 WIB"
        );
        assert!(!nanti.berlaku());
    }

    #[test]
    fn a_chosen_date_becomes_the_end_of_that_day_in_wib_and_the_past_is_refused() {
        let skrg = utc("2026-12-14T03:00:00Z");
        assert_eq!(
            batas_dari_tanggal("2026-12-31", skrg).as_deref(),
            Some("2026-12-31T23:59:59+07:00")
        );
        assert!(
            batas_dari_tanggal("2026-12-14", skrg).is_some(),
            "hari ini masih boleh"
        );
        assert!(
            batas_dari_tanggal("2026-12-13", skrg).is_none(),
            "kemarin sudah lewat"
        );
        assert!(batas_dari_tanggal("", skrg).is_none());
        assert!(batas_dari_tanggal("31/12/2026", skrg).is_none());
    }
}
