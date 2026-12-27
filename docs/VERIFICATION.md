# Verifikasi Mihon Desktop 0.3.1

Pengujian lokal pada 25 Desember 2026 memakai macOS Apple Silicon, rustc 1.100.0 dan Zig 0.14.1. Hasil di bawah mencakup source pada branch lokal `desktop`.

## Hasil

| Perintah | Hasil |
| --- | --- |
| `cargo run --offline --locked --example setup_suwayomi` | Unduhan daring diverifikasi pada 0.2.0. Tes 0.3.1 memeriksa SHA-256 dan memasang ulang runtime dari arsip resmi di folder sementara. |
| `sh tests/android-fixture/build.sh` | APK contoh terbuat dari [source uji](../tests/android-fixture/README.md) dan lolos uji ZIP. |
| `MIHON_TEST_APK="$PWD/target/android-fixture/demo.apk" MIHON_TEST_ARCHIVE=/private/tmp/mihon-suwayomi-mac-arm64.tar.gz cargo test --locked --offline -- --include-ignored` | 40 lulus, 0 gagal. 10 tes OPDS, 14 tes navigasi dan antarmuka, 4 tes pustaka, 4 tes proses MCP, 5 tes repositori dan 3 tes Suwayomi. |
| `cargo fmt --all -- --check` | Lulus. |
| `cargo clippy --locked --offline --all-targets -- -D warnings` | Lulus, tanpa peringatan. |
| `cargo build --release --locked --offline` | Kedua executable macOS arm64 berhasil dibuat. |
| `cargo build --release --locked --offline --target x86_64-apple-darwin` | Kedua executable macOS Intel berhasil dibuat. |
| `python3 scripts/package.py macos --intel target/x86_64-apple-darwin/release` | Paket universal dan bundel .app dibuat. |
| `ZIG=/private/tmp/mihon-cross-tools/ziglang/zig CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=6 ./scripts/cross.sh` | Build rilis Windows x64 dan GNU/Linux x64 berhasil. Lokasi Zig ini khusus lingkungan pengujian. |
| `python3 scripts/check_package.py` | Ketiga arsip lulus pemeriksaan checksum, format dan arsitektur. Server Mac dari arsip berhasil menjalankan initialize, tools/list dan list_library dalam dua mode. |
| `(cd dist && shasum -a 256 -c *.sha256)` | Ketiga checksum sesuai. |
| `codesign --verify --deep --strict --verbose=2 "dist/Mihon Desktop.app"` | Tanda tangan ad hoc valid. |
| `plutil -lint "dist/Mihon Desktop.app/Contents/Info.plist"` | OK. |
| `python3 /private/tmp/mihon-ui-check/verify_v031.py` | Pengujian sementara menjalankan .app lokal dan hasil ekstraksi ZIP dengan CBZ tiga halaman. MCP menyimpan progres halaman 2 saat jendela aktif. Riwayat dan data tersimpan sama. |

Suwayomi v2.4.2373 menerima APK uji, memuat sumber berbahasa Indonesia dan mengembalikan hasil pencarian. Tes mengunduh tiga gambar dari loopback, membuka CBZ saat server berhenti, lalu memeriksa progres halaman 2 setelah server dimulai lagi. Sesudah APK dilepas, halaman 3 tetap bisa dibaca. Pengujian antarmuka mencakup pembatalan pemasangan setelah drag-and-drop, tombol daftar bab dan kembalinya pembaca ke tab Ekstensi.

Pada versi 0.2.0 pengujian awal aplikasi lokal gagal dengan `SIGKILL (Code Signature Invalid)`. Skrip kini mengganti executable dengan berkas baru saat mengemas ulang. Kedua salinan aplikasi berhasil dijalankan setelah perbaikan. Fixture dan skrip di /private/tmp khusus pengujian lokal. Tes setara untuk logika pembaca serta pertukaran pesan ada di src/ui/tests.rs dan tests/mcp.rs.

## Tautan Keiyoushi

Pada 0.3.0, menempelkan alamat halaman GitHub mengirim HTML ke pembaca Protobuf Suwayomi. Tes regresi mengonfirmasi alamat yang keliru. Versi 0.3.1 menerjemahkan `https://github.com/keiyoushi/extensions` ke [indeks resmi Keiyoushi](https://github.com/keiyoushi/extensions/raw/repo/index.pb) sebelum pemeriksaan duplikat dan konfirmasi.

Dalam profil sementara di macOS, pemanggilan `Client::add_repository` memakai URL halaman tersebut, lalu `Client::repositories` mengembalikan 1.777 entri, termasuk 96 dengan kode bahasa `id`. Angka dapat berubah. Tidak ada ekstensi pihak ketiga yang dipasang selama tes ini.

## Repositori ekstensi

Suwayomi menerima indeks uji `index.min.json` melalui API GraphQL. Repositori lokal hanya berisi APK dari source proyek. Tes memastikan daftar paket tidak memicu pemasangan dan alamat repositori yang berubah membatalkan tindakan. Versi 1.4.1 berhasil dipasang dan diperbarui ke 1.4.2. Setelah server dimulai ulang, repositori tetap ada. Sesudah repositori dihapus, ekstensi 1.4.2 masih terpasang.

Tes repositori lokal sempat menghasilkan HTTP 404. Setelah soket yang diterima menunggu permintaan lengkap, pengujian khusus repositori dan seluruh rangkaian tes lulus.

Tes egui memeriksa tombol Repositori di jendela minimum, filter nama, paket, bahasa dan pembaruan. Klik Pasang lalu Batal mempertahankan daftar tanpa menjalankan pemasangan.

## Batas bukti

Windows dan Linux diuji melalui kompilasi silang serta pemeriksaan arsip dan executable. Keduanya belum dijalankan di OS asli. Irisan Intel dalam paket Mac belum diuji langsung pada Mac Intel. CI native tiga OS tersedia di .github/workflows/desktop.yml dan belum dijalankan di GitHub. Katalog diuji dengan server lokal. Belum ada pengujian terhadap katalog HTTPS milik pengguna.

Temuan dari source Android tercatat di [desain](superpowers/specs/2026-12-24-desktop-design.md). Proyek ini memakai implementasi Rust independen. Belum ada pengujian APK pihak ketiga, situs daring melalui ekstensi, atau server Suwayomi pengguna. Hasil uji APK hanya berlaku untuk contoh yang dibuat di proyek ini.

## Pustaka SQLite dan impor cadangan Mihon (branch `feat/backup-import`)

Pemeriksaan otomatis pada 27 Desember 2026 memakai macOS 27.3 arm64, rustc 1.100.0, dari commit `e52121c` ditambah dokumentasi README. Status: **otomatis lulus; penerimaan manual dengan ekspor Mihon asli belum dijalankan**, jadi fitur 1.1 belum ditandai selesai.

| Perintah | Hasil |
| --- | --- |
| `cargo fmt --all -- --check` | Lulus. |
| `cargo clippy --locked --all-targets -- -D warnings` | Lulus, tanpa peringatan. |
| `cargo test --locked` | 75 lulus, 0 gagal, 2 diabaikan: unit pustaka 17, unit aplikasi 22, `tests/backup.rs` 8, `tests/library.rs` 11, `tests/mcp.rs` 7, `tests/repository.rs` 4 (1 diabaikan), `tests/suwayomi.rs` 6 (1 diabaikan). |
| `cargo build --locked --release` | Kedua executable release macOS arm64 berhasil dibuat. |
| `python3 scripts/package.py macos` | Lulus; menghasilkan `dist/Horust-0.3.1-macos-arm64.zip` dengan SHA-256 `665ca8bfb1c90fb396582df62177c09cd02a580c44fb0a12fd619af9bb7be45f`. |
| `rg -n "library\.json" src` | Hanya `src/library/db.rs`: pembacaan berkas lama di jalur migrasi dan pesan verifikasi cadangannya. Tidak ada pembacaan/penulisan `library.json` lain. |
| `HORUST_REAL_BACKUP=/tmp/horust-real.tachibk cargo test --locked --lib real_backup_parses -- --nocapture` | Gagal: `Cadangan tidak berisi pustaka`. Berkas satu-satunya di host adalah cadangan otomatis Suwayomi 300 byte tanpa seri, bukan ekspor pustaka Mihon. |

Belum diverifikasi: impor ekspor `.tachibk` asli dari Mihon, laporan sumber dengan Suwayomi terhubung, impor ulang pada data asli, migrasi `library.json` berisi komik pengguna nyata, dan penguncian antarmuka saat impor pada aplikasi rilis (semuanya diuji dengan fixture sintetis dan tes otomatis). Langkah penerimaan manual di rencana Task 9 tetap wajib sebelum 1.1 dinyatakan selesai.
