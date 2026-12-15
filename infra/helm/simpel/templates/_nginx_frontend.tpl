{{- /*
  Potongan nginx yang dipakai bersama oleh ConfigMap Portal dan Perlengkapan. Helm MENGGANTI nginx.conf di
  image dengan yang dari ConfigMap, jadi aturan yang hanya ada di antarmuka/<aplikasi>/nginx.conf tak pernah berlaku
  di staging dan produksi. Dua aplikasi, satu sumber: potongan ini dipakai keduanya.

  Berkas ber-hash tak pernah berubah isinya, tetapi sw.js, daftar-pwa.js dan manifest berada di alamat
  tetap: bila disajikan `immutable 1y` oleh aturan berkas statis, versi yang rusak tak bisa diganti sampai
  pengguna menghapus data situs. `add_header` tidak diwarisi: tiap location yang menyetel satu header
  kehilangan yang tingkat server, jadi header keamanan diulang.
*/ -}}

{{- define "simpel.nginx.headerKeamanan" -}}
add_header X-Frame-Options "SAMEORIGIN" always;
add_header X-Content-Type-Options "nosniff" always;
add_header X-XSS-Protection {{ .xss | quote }} always;
add_header Referrer-Policy "strict-origin-when-cross-origin" always;
add_header Strict-Transport-Security "max-age=31536000; includeSubDomains" always;
add_header Permissions-Policy "camera=(), microphone=(), geolocation=()" always;
add_header Content-Security-Policy $simpel_csp always;
{{- end -}}

{{- /* Argumen: dict "awalan" <regex awalan jalur> "xss" <nilai X-XSS-Protection>. Harus berada SEBELUM
       blok regex berkas statis: nginx memakai regex pertama yang cocok. */ -}}
{{- define "simpel.nginx.lokasiPwa" -}}
location ~ ^{{ .awalan }}/(?:sw\.js|daftar-pwa\.js)$ {
    try_files $uri =404;
    add_header Cache-Control "no-cache, no-store, must-revalidate" always;
    add_header Pragma "no-cache" always;
    {{- include "simpel.nginx.headerKeamanan" . | nindent 4 }}
    expires 0;
}

location ~ ^{{ .awalan }}/manifest\.webmanifest$ {
    try_files $uri =404;
    default_type application/manifest+json;
    add_header Cache-Control "no-cache, no-store, must-revalidate" always;
    add_header Pragma "no-cache" always;
    {{- include "simpel.nginx.headerKeamanan" . | nindent 4 }}
    expires 0;
}
{{- end -}}


{{- /* Peta penerimaan Brotli (tingkat http). WASM adalah >99% byte yang diunduh, dan image nginx tak punya
       modul Brotli: Dockerfile membuat `.wasm.br` dan `.wasm.gz`, nginx menegosiasikannya sendiri.
       `$terima_br` bernilai 1 hanya bila klien mencantumkan `br`. Penolakan eksplisit (`br;q=0`) harus
       menang atas aturan umum di bawahnya: regex pertama yang cocok yang berlaku. */ -}}
{{- define "simpel.nginx.petaBrotli" -}}
map $http_accept_encoding $terima_br {
    default 0;
    "~*(^|[\s,])br\s*;\s*q=0(\.0*)?\s*(,|$)" 0;
    "~*(^|[\s,])br\s*(;|,|$)" 1;
}
{{- end -}}

{{- /* Argumen: dict "xss" <nilai X-XSS-Protection>. `.wasm.br` hanya untuk dialihkan nginx (internal), dan
       hanya dipilih bila berkasnya ada: build tanpa .br tidak pernah mengiklankan pengodean yang tak
       diterapkan. Tanpa .br, `gzip_static` memakai `.wasm.gz`, lalu gzip dinamis. */ -}}
{{- define "simpel.nginx.lokasiWasm" -}}
location ~* \.wasm\.br$ {
    internal;
    default_type application/wasm;
    gzip off;
    expires 1y;
    add_header Cache-Control "public, immutable";
    add_header Content-Encoding "br";
    add_header Vary "Accept-Encoding";
    {{- include "simpel.nginx.headerKeamanan" . | nindent 4 }}
}

location ~* \.wasm$ {
    set $layani_br "";
    if ($terima_br) { set $layani_br "1"; }
    if (!-f $request_filename.br) { set $layani_br ""; }
    if ($layani_br) { rewrite ^(.*)$ $1.br last; }
    gzip_static on;
    expires 1y;
    add_header Cache-Control "public, immutable";
    {{- include "simpel.nginx.headerKeamanan" . | nindent 4 }}
}
{{- end -}}
