<div align="center">
  <img src="assets/Horust.png" alt="Logo Horust" width="140">
  <h1 align="center">Horust</h1>
  <p align="center"><strong>Baca komik di desktop — lokal, offline, dan tanpa akun.</strong></p>
  <p align="center">
    Pustaka gambar/CBZ/ZIP, katalog OPDS, ekstensi Android lewat Suwayomi, dan server MCP lokal.
  </p>
  <p align="center">
    <img alt="Version" src="https://img.shields.io/badge/version-0.3.1-0D1117?style=flat&logo=github&logoColor=white">
    <img alt="License" src="https://img.shields.io/badge/license-Apache--2.0-blue?style=flat">
    <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-light?style=flat">
    <img alt="Built with Rust" src="https://img.shields.io/badge/build-Rust-stable-orange?style=flat&logo=rust&logoColor=white">
    <img alt="CI" src="https://img.shields.io/github/actions/workflow/status/KISHORADEAN/Horust/desktop.yml?branch=main&label=CI&style=flat">
  </p>
</div>

Horust adalah edisi komunitas untuk membaca komik di Windows, Linux, dan macOS. Aplikasi ini independen dari [Mihon untuk Android](https://github.com/mihonapp/mihon); desain dan tata letak file merujuk pada proyek tersebut, tanpa afiliasi. Antarmuka dan server MCP ditulis dalam Rust.

## Fitur

**Pustaka & pembaca**
- Impor folder gambar, CBZ, atau ZIP; baca tanpa mengekstrak ke disk.
- Impor cadangan Mihon (`.tachibk`, `.proto.gz`, atau protobuf mentah) dari **Pengaturan → Impor cadangan Mihon**.
- Sampul dan `ComicInfo.xml` opsional, kategori, favorit, pencarian, progres bab, dan pemindaian ulang.
- Mode kiri-ke-kanan, kanan-ke-kiri, dan webtoon; penanda bab; layar penuh.
- JPEG, PNG, WebP, GIF, dan BMP; gambar animasi menampilkan bingkai pertama.

**Katalog & ekstensi**
- Katalog OPDS 1.2 untuk menjelajahi subkatalog dan mengunduh arsip ke pustaka.
- Ekstensi Android melalui Suwayomi Server lokal: unduh, pasang, perbarui, dan lepas.
- Repositori ekstensi pilihan pengguna, termasuk Keiyoushi, dengan konfirmasi tiap pemasangan.
- Server Suwayomi hanya mendengarkan di `127.0.0.1` dengan kredensial acak.

**MCP lokal**
- Server MCP melalui stdio, tanpa port jaringan.
- Alat baca pustaka, daftar bab, dan progres; `--read-only` untuk mode hanya-baca.
- Konfigurasi siap tempel dari **Pengaturan → Salin konfigurasi MCP**.

## Mulai pakai

1. **Ekstrak paket** ke satu folder: `horust.exe` (Windows), `./horust` (Linux), atau `Horust.app` (macOS). Paket macOS universal dan ditandatangani ad hoc; belum ada notarization Apple atau tanda tangan penerbit Windows.
2. **Impor komik**: seret CBZ, ZIP, atau folder seri ke jendela. Untuk banyak seri, pilih **Impor koleksi**.
3. **Baca**: klik sampul untuk memilih bab, menyimpan kategori, atau menambahkan favorit. Nomor di sampul menunjukkan bab belum selesai. **Pindai ulang** mencari bab baru di seri yang sudah diimpor.
4. **Katalog**: buka **Katalog**, masukkan URL feed OPDS 1.2, jelajahi subkatalog, dan unduh arsip ke pustaka. Login Basic memerlukan HTTPS atau localhost; kredensial hanya di memori sesi.

Contoh struktur folder untuk **Impor koleksi**:

```text
Komik/
  Lintasan/
    ComicInfo.xml
    cover.jpg
    Bab 1/
      1.jpg
      2.jpg
      10.jpg
    Bab 2.cbz
  Pagi/
    Bab 1.zip
```

Sampul dan `ComicInfo.xml` opsional. Aplikasi membaca arsip tanpa mengekstrak ke disk; file asli tetap di tempatnya. Mengeluarkan seri menghapus catatan seri dan progresnya dari pustaka. Jangan memindahkan file sumber jika ingin mempertahankan ID saat memindai ulang.

Di Linux, gunakan desktop X11 atau Wayland dengan OpenGL dan layanan portal pemilih berkas. Paket Debian/Ubuntu contoh: `libgl1`, `libxkbcommon0`, `libx11-6`, `libwayland-client0`, `xdg-desktop-portal`, dan backend portal desktop. Font CJK sistem membantu menampilkan judul Jepang.

<details>
<summary>Ekstensi Android dan Suwayomi</summary>

1. Buka **Ekstensi → Unduh dan mulai**. Aplikasi mengambil paket [Suwayomi Server v2.4.2373](https://github.com/Suwayomi/Suwayomi-Server/releases/tag/v2.4.2373) dari GitHub sekali, memeriksa SHA-256, lalu mengekstrak Java dan server. Jika arsip resmi sudah ada, pilih **Pilih arsip resmi**; pada sesi berikutnya pilih **Mulai lokal**.
2. Pilih **Repositori** dan tempel alamat indeks dari penerbit tepercaya. Indeks bisa `index.pb`, `index.min.json`, atau `repo.json`. Klik **Tambah**, periksa tujuan, lalu konfirmasi. **Kelola** untuk menambah atau menghapus repositori; menghapus repositori tidak menghapus ekstensi terpasang.
3. Cari nama ekstensi atau paket, pilih bahasa (misalnya **ID**), lalu **Pasang** dan periksa nama paket, repositori, dan alamat berkas sebelum mengonfirmasi. Untuk APK milik sendiri, pilih **Pasang APK** atau seret file ke jendela.
4. Pilih sumber dan klik **Populer**, atau masukkan judul lalu **Cari**. Buka **Daftar bab → Unduh & baca**. Aplikasi memeriksa gambar dan menyimpan bab lengkap di `downloads/suwayomi` sebagai CBZ. Bab tetap tersedia di **Pustaka** dan MCP setelah server berhenti. Batas per bab: 5.000 halaman dan 512 MiB. Progres baca disimpan di desktop.
5. Buka **Repositori → Pembaruan** untuk menyaring paket versi baru, lalu **Perbarui** dan konfirmasi. **Terpasang → Lepas** untuk mencopot ekstensi; unduhan desktop tetap ada. **Hentikan** menutup server lokal; menutup aplikasi secara normal juga menghentikannya.

**Keiyoushi** memakai [indeks resmi](https://github.com/keiyoushi/extensions/raw/repo/index.pb). Sejak 0.3.1, menempelkan `https://github.com/keiyoushi/extensions` menampilkan alamat indeks tersebut sebelum konfirmasi. Jika repositori sudah terdaftar, klik **Muat ulang**. Untuk repositori GitHub lain, salin URL indeks dari README penerbit.

**Keamanan:** ekstensi menjalankan kode dengan izin akun server. Gunakan hanya repositori/berkas dari penerbit yang tepercaya. Tidak ada repositori atau APK bawaan; aplikasi meminta konfirmasi untuk setiap pemasangan/pembaruan. Suwayomi dapat memilih berkas JAR jika penerbit menyediakannya, dan konfirmasi menampilkan alamat yang dilaporkan server. Aplikasi tidak memverifikasi identitas penerbit.

Repositori disimpan di server Suwayomi yang aktif. Gunakan HTTPS tanpa login, parameter, atau fragmen; HTTP hanya untuk loopback komputer server. Menu **Repositori** membutuhkan API GraphQL Suwayomi dengan extension store. Jika tidak tersedia di server lama, gunakan **Pasang APK**, perbarui server, atau **Muat ulang** indeks.

Server lokal hanya mendengarkan di `127.0.0.1` pada port sementara. Kredensial acak, basis data, APK terpasang, dan log berada di subfolder privat `suwayomi-data` dalam direktori data aplikasi; simpan folder ini dengan aman. Berkas pendukung ada di `suwayomi-runtime-v2.4.2373`. Pemasangan manual dari source: `cargo run --locked --example setup_suwayomi -- /jalur/ke/arsip`.

Untuk server sendiri, masukkan alamat dasar seperti `http://127.0.0.1:4567` atau `https://komik.example.org` tanpa `/api/v1`. Dukung tanpa login atau Basic, dengan HTTP terbatas ke loopback. **Putuskan** menghapus sesi desktop dan menjaga server tetap berjalan. Perubahan repositori/ekstensi memengaruhi semua pengguna server tersebut.

Kompatibilitas mengikuti [API ekstensi Suwayomi](https://github.com/Suwayomi/Suwayomi-Server/blob/v2.4.2373/server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/PackageTools.kt) versi 1.3–1.6. Fitur khusus Android, WebView, login interaktif, dan pengaturan khusus sumber dapat membuat sebagian ekstensi tidak berfungsi. Mode lokal menonaktifkan WebView. MCP hanya mengakses pustaka desktop dan tidak dapat memasang APK.

</details>

## Kontrol

| Aksi | Tombol |
| --- | --- |
| Halaman kiri atau kanan | Panah kiri dan kanan, atau klik sisi halaman |
| Maju satu halaman | Spasi atau Page Down |
| Mundur satu halaman | Page Up |
| Awal dan akhir bab | Home dan End |
| Gulir webtoon | Roda, trackpad, panah atas dan bawah |
| Pasang atau lepas penanda bab | B |
| Sembunyikan dan tampilkan kontrol | Tab atau klik bagian tengah halaman |
| Layar penuh | F11 |
| Kembali dari pembaca | Esc |
| Fokus pencarian di pustaka | Ctrl+F atau Cmd+F |

Mode kiri ke kanan, kanan ke kiri, dan webtoon tersedia dari pembaca atau **Pengaturan**. Halaman terakhir menandai bab selesai. Membaca ulang mempertahankan status ini. Klik **Selesai** pada bab untuk mereset progresnya.

## Server MCP lokal

Di **Pengaturan**, pilih **Salin konfigurasi MCP**. Tempel JSON pada klien yang mendukung `mcpServers`. Klien menjalankan server melalui [stdio](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports). Tidak ada port yang perlu dibuka. Konfigurasi awal mengaktifkan tiga alat baca. Hapus argumen `--read-only` untuk memakai kedelapan alat, termasuk perubahan progres. Lihat [contoh panggilan dan parameter](docs/MCP.md).

Aplikasi dan server menyimpan pustaka di direktori data lokal akun yang sama. Lokasi aktif ditampilkan di **Pengaturan**. Variabel `HORUST_HOME` bisa mengganti direktori ini. Pustaka aktif ada di `library.db` (SQLite); `library.lock` hanya dipakai saat migrasi pertama, `settings.json` menyimpan pengaturan, dan `downloads` berisi unduhan. `library.json` dari versi lama dimigrasikan otomatis saat pertama dibuka, lalu dibiarkan di tempatnya dan tidak dibaca atau ditulis lagi; salinan byte-identiknya tersimpan di `backups/library-v1-*.json`. Tutup kedua program sebelum menyalin data untuk cadangan. Sertakan komik asli secara terpisah. Jalur berkas dalam pustaka bersifat absolut.

## Impor cadangan Mihon

Di **Pengaturan**, pilih **Impor cadangan Mihon** lalu pilih berkas `.tachibk` (termasuk `.proto.gz` atau protobuf mentah). Seri, bab jarak jauh, kategori, favorit, riwayat, penanda, dan progres masuk langsung ke pustaka tanpa mengunduh gambar. Impor ulang berkas yang sama memperbarui data tanpa menggandakan entri, dan progres hasil impor tidak hilang saat digabung dengan bab lokal. Laporan setelah impor menampilkan jumlah baru, digabung, dan gagal per jenis, sumber tanpa ekstensi terpasang, serta status ekstensi tiap sumber melalui Suwayomi bila terhubung. Fitur ini hanya mengimpor; Horust belum mengekspor cadangan Mihon.

## Batas versi ini

- Dukungan berkas lokal terbatas pada folder gambar serta CBZ/ZIP tanpa sandi. Belum mendukung RAR/CBR, 7z, EPUB, atau tracker.
- Bab jarak jauh hasil impor cadangan tampil sebagai **Belum diunduh** dan belum dapat dibuka sampai fitur unduh tersedia; membaca dan penanda tetap dapat diubah.
- Menu Katalog menggunakan [OPDS 1.2](https://specs.opds.io/opds-1.2). Katalog mendukung tautan satu origin tanpa pengalihan dan arsip CBZ/ZIP hingga 512 MiB. Pencarian katalog menyaring halaman yang sedang dibuka.
- Pembaca memuat satu halaman hingga 64 MiB terkompresi. Halaman webtoon panjang dibagi menjadi beberapa tekstur. Citra di atas 32 megapiksel atau lebih lebar dari batas GPU dapat diperkecil. Bab besar dapat membutuhkan waktu lebih lama untuk dipindai.

## Build dari source

Pakai Rust stable beserta Cargo dan linker native sistem. Windows memakai toolchain MSVC dan Visual Studio Build Tools dengan dukungan C++. macOS memakai Xcode Command Line Tools. Di Ubuntu instal `build-essential` dan `pkg-config`. Rust 1.100.0 dipakai untuk build lokal.

```sh
cargo build --locked --release
cargo run --locked --release --bin horust
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Tes OPDS dan Suwayomi membuka server sementara di loopback. Panduan uji APK asli buatan sendiri ada dalam `tests/android-fixture/README.md` di source. Kedua executable berada dalam `target/release`. Untuk membuat paket di OS tujuan gunakan Python 3.11+ dan salah satu perintah berikut.

```sh
python3 scripts/package.py linux
python scripts/package.py windows
# macOS Apple Silicon, untuk paket universal
rustup target add x86_64-apple-darwin
cargo build --locked --release --target x86_64-apple-darwin
python3 scripts/package.py macos --intel target/x86_64-apple-darwin/release
```

Workflow GitHub Actions menguji dan mengemas kedua executable pada masing-masing OS. Hasil build masuk ke `dist/` bersama checksum SHA-256. Lisensi proyek tersedia di LICENSE dan atribusi di NOTICE.

### Build silang dari macOS

Paket Windows x64 dan Linux x64 juga bisa dibangun di Mac dengan Zig 0.14.1. Pasang target Rust dan tentukan lokasi executable Zig. Skrip memakai pustaka sistem dari Zig dan arsip impor dari Cargo. Uji aplikasi pada OS sasaran sebelum mendistribusikannya.

```sh
rustup target add x86_64-unknown-linux-gnu x86_64-pc-windows-gnu
ZIG=/jalur/absolut/zig ./scripts/cross.sh
python3 scripts/check_package.py
```

Pemeriksaan mencakup checksum paket, format executable, arsitektur, dan uji MCP jika OS paket sama dengan OS host. Untuk memperbarui ikon Mac di source, jalankan `cargo run --example icon` lalu `iconutil -c icns target/Horust.iconset -o assets/Horust.icns`.

## Lisensi

Horust dilisensikan di bawah [Apache License 2.0](LICENSE). Lihat [NOTICE](NOTICE) untuk atribusi pada desain/tata letak file Mihon dan integrasi Suwayomi (MPL-2.0).