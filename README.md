# Mihon Desktop 0.3.1

Edisi komunitas untuk membaca komik di Windows, Linux, dan macOS. Antarmuka dan server MCP ditulis dalam Rust. Proyek ini independen dari [Mihon untuk Android](https://github.com/mihonapp/mihon).

## Mulai membaca

1. Ekstrak seluruh paket ke satu folder. Windows menggunakan `mihon-desktop.exe`, Linux menggunakan `./mihon-desktop`, dan macOS menggunakan `Mihon Desktop.app`. Paket macOS bersifat universal dan ditandatangani secara ad hoc. Belum ada notarization Apple atau tanda tangan penerbit Windows.
2. Seret CBZ, ZIP, atau folder seri ke jendela. Pilih **Impor koleksi** jika satu folder berisi beberapa seri. Gambar yang didukung meliputi JPEG, PNG, WebP, GIF dan BMP. Untuk gambar animasi, pembaca menampilkan bingkai pertama.
3. Klik sampul untuk memilih bab, menyimpan kategori, atau menambahkan favorit. Nomor pada sampul menunjukkan jumlah bab yang belum selesai. Klik **Pindai ulang** untuk menemukan bab baru pada seri yang sudah diimpor.
4. Buka **Katalog** untuk memasukkan URL feed OPDS 1.2 milikmu. Jelajahi subkatalog dan unduh arsip ke pustaka. Login Basic memerlukan HTTPS atau localhost. Kredensial hanya berada di memori selama sesi. Klik **Putuskan** untuk membersihkannya.

Di Linux gunakan desktop X11 atau Wayland dengan OpenGL dan layanan portal pemilih berkas. Contoh paket Debian/Ubuntu adalah `libgl1`, `libxkbcommon0`, `libx11-6`, `libwayland-client0`, `xdg-desktop-portal` dan backend portal desktop. Font CJK sistem membantu menampilkan judul Jepang.

Contoh untuk **Impor koleksi**, pilih folder `Komik`. Untuk **Tambah seri**, pilih `Lintasan`.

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

Sampul dan ComicInfo.xml opsional. Aplikasi membaca arsip tanpa mengekstrak ke disk. File asli tetap di tempatnya. Mengeluarkan seri menghapus catatan seri dan progresnya dari pustaka. Jangan memindahkan file sumber jika ingin mempertahankan ID saat memindai ulang.

## Ekstensi Android

1. Buka **Ekstensi → Unduh dan mulai**. Aplikasi mengambil paket [Suwayomi Server v2.4.2373](https://github.com/Suwayomi/Suwayomi-Server/releases/tag/v2.4.2373) dari GitHub sekali, memeriksa SHA-256, lalu mengekstrak Java dan server. Jika arsip resmi sudah ada, gunakan **Pilih arsip resmi**. Pada sesi berikutnya pilih **Mulai lokal**.
2. Pilih **Repositori** dan tempel alamat indeks dari penerbit tepercaya. Indeks bisa memakai `index.pb`, `index.min.json`, atau `repo.json`. Klik **Tambah**, periksa tujuan, lalu konfirmasi. Gunakan **Kelola** untuk menambahkan alamat lain atau menghapus repositori. Menghapus repositori mempertahankan ekstensi terpasang.
3. Cari nama ekstensi atau nama paket. Pilih bahasa, misalnya **ID**. Klik **Pasang** lalu periksa nama paket, repositori dan alamat berkas sebelum mengonfirmasi. Untuk APK yang sudah kamu miliki, pilih **Pasang APK** atau seret satu file ke jendela.
4. Pilih sumber dan klik **Populer**, atau masukkan judul lalu klik **Cari**. Buka **Daftar bab → Unduh & baca**. Aplikasi memeriksa gambar dan menyimpan bab lengkap di `downloads/suwayomi` sebagai CBZ. Bab tetap tersedia di **Pustaka** dan MCP setelah server dihentikan. Batas per bab 5.000 halaman dan 512 MiB. Progres baca disimpan di desktop.
5. Buka **Repositori → Pembaruan** untuk menyaring paket dengan versi baru. Klik **Perbarui** dan konfirmasi. Gunakan **Terpasang → Lepas** untuk mencopot ekstensi di server. Unduhan desktop tetap ada. **Hentikan** menutup server lokal. Menutup aplikasi secara normal juga menghentikannya.

**Keiyoushi** memakai [indeks resmi](https://github.com/keiyoushi/extensions/raw/repo/index.pb). Sejak versi 0.3.1, menempelkan `https://github.com/keiyoushi/extensions` akan menampilkan alamat indeks tersebut sebelum konfirmasi. Jika repositori sudah terdaftar, klik **Muat ulang**. Untuk repositori GitHub lain, salin URL indeks dari README penerbit.

**Ekstensi menjalankan kode dengan izin akun server.** Gunakan hanya repositori dan berkas dari penerbit yang kamu percaya. Tidak ada repositori atau APK bawaan. Aplikasi meminta konfirmasi untuk setiap pemasangan dan pembaruan. Suwayomi dapat memilih berkas JAR saat penerbit menyediakannya. Konfirmasi menampilkan alamat yang dilaporkan server. Aplikasi tidak memverifikasi identitas penerbit.

Repositori disimpan di server Suwayomi yang aktif. Gunakan alamat HTTPS tanpa login, parameter, atau fragmen. HTTP hanya didukung di loopback yang mengacu pada komputer server. Menu **Repositori** membutuhkan API GraphQL Suwayomi dengan dukungan extension store. Jika menu tersebut tidak tersedia di server lama, gunakan **Pasang APK** atau perbarui server. Gunakan **Muat ulang** untuk mengambil ulang indeks.

Server lokal hanya mendengarkan di `127.0.0.1` pada port sementara. Kredensial acak, basis data, APK terpasang dan log berada di subfolder privat `suwayomi-data` dalam direktori data aplikasi. Simpan folder ini dengan aman. Berkas pendukung ada di `suwayomi-runtime-v2.4.2373`. Jika diperlukan, pemasangan manual dari source memakai `cargo run --locked --example setup_suwayomi -- /jalur/ke/arsip`.

Untuk server sendiri, masukkan alamat dasar seperti `http://127.0.0.1:4567` atau `https://komik.example.org` tanpa `/api/v1`. Mendukung akses tanpa login atau Basic, dengan HTTP terbatas ke loopback. **Putuskan** menghapus sesi desktop dan membiarkan server tersebut berjalan. Perubahan repositori dan ekstensi memengaruhi semua pengguna server tersebut.

Kompatibilitas mengikuti [API ekstensi Suwayomi](https://github.com/Suwayomi/Suwayomi-Server/blob/v2.4.2373/server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/PackageTools.kt) versi 1.3–1.6. Fitur khusus Android, WebView, login interaktif dan pengaturan khusus sumber dapat membuat sebagian ekstensi tidak berfungsi. Mode lokal menonaktifkan WebView. MCP hanya mengakses pustaka desktop dan tidak dapat memasang APK.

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

Aplikasi dan server menyimpan pustaka di direktori data lokal akun yang sama. Lokasi aktif ditampilkan di **Pengaturan**. Variabel `MIHON_DESKTOP_HOME` bisa mengganti direktori ini. Folder berisi `library.json`, `library.lock`, `settings.json` dan subfolder `downloads` bila ada unduhan. Tutup kedua program sebelum menyalin data untuk cadangan. Sertakan komik asli secara terpisah. Jalur berkas dalam pustaka bersifat absolut.

## Batas versi ini

- Dukungan berkas lokal terbatas pada folder gambar serta CBZ/ZIP tanpa sandi. Belum mendukung RAR/CBR, 7z, EPUB, tracker atau cadangan Android.
- Menu Katalog menggunakan [OPDS 1.2](https://specs.opds.io/opds-1.2). Katalog mendukung tautan satu origin tanpa pengalihan dan arsip CBZ/ZIP hingga 512 MiB. Pencarian katalog menyaring halaman yang sedang dibuka.
- Pembaca memuat satu halaman hingga 64 MiB terkompresi. Halaman webtoon panjang dibagi menjadi beberapa tekstur. Citra di atas 32 megapiksel atau lebih lebar dari batas GPU dapat diperkecil. Bab besar dapat membutuhkan waktu lebih lama untuk dipindai.

## Build dari source

Pakai Rust stable beserta Cargo dan linker native sistem. Windows memakai toolchain MSVC dan Visual Studio Build Tools dengan dukungan C++. macOS memakai Xcode Command Line Tools. Di Ubuntu instal `build-essential` dan `pkg-config`. Rust 1.100.0 dipakai untuk build lokal.

```sh
cargo build --locked --release
cargo run --locked --release --bin mihon-desktop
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

Pemeriksaan mencakup checksum paket, format executable, arsitektur, dan uji MCP jika OS paket sama dengan OS host. Untuk memperbarui ikon Mac di source, jalankan `cargo run --example icon` lalu `iconutil -c icns target/Mihon.iconset -o assets/Mihon.icns`.
