# Mihon Desktop • desain edisi komunitas

Pengguna ingin pembaca desktop berbasis Rust dengan server MCP untuk Windows, Linux, dan macOS. Tujuan utamanya adalah menemukan komik, membacanya, lalu melanjutkan bacaan yang sama lewat aplikasi atau asisten lokal.

## Bukti dari source

Peninjauan statis [mihonapp/mihon pada f0c8cca](https://github.com/mihonapp/mihon/tree/f0c8ccac1594433af68add8fd8ee0d02d2b1291e). Batas pemeriksaan adalah kode Android, tanpa eksekusi APK. Setiap baris mencatat temuan langsung.

| Pertanyaan | Bukti di repositori | Temuan |
| --- | --- | --- |
| Bagaimana memuat koleksi? | source-local, LocalSource.kt, getSearchManga dan getChapterList | Folder seri berisi folder bab atau arsip. Urutan alami, sampul, ComicInfo.xml. |
| Apa yang disimpan? | data/src/main/sqldelight/tachiyomi/data, chapter.sq dan history.sq | Status selesai, penanda, halaman terakhir dan waktu baca per bab. |
| Bagaimana navigasi? | app, ui/reader/setting/ReadingMode.kt | Kiri ke kanan, kanan ke kiri, vertikal dan gulir panjang. |
| Apa batas portabilitas? | app, extension/util/ExtensionLoader.kt, loadExtension | Menggunakan Android PackageManager dan DelegateLastClassLoaderCompat untuk APK. |
| Bagaimana sumber daring bekerja? | source-api, Source.kt | Antarmuka pencarian, pembaruan, bab dan halaman. |

## Pendekatan

Pilihan teknis pengembang adalah dua program Rust berbagi pustaka lokal. egui memberi antarmuka desktop tanpa runtime JavaScript. Webview akan menambah lapisan UI terpisah. Integrasi Suwayomi dapat memakai layanan eksternal untuk sumber, tetapi memerlukan proses tambahan. Untuk versi ini, katalog OPDS 1.2 yang dipilih pembaca menyediakan unduhan arsip. Menjalankan APK langsung membutuhkan lingkungan Android. Kesetaraan seluruh fitur, tracker, dan pemulihan cadangan Android belum ditargetkan.

## Alur dan batas data

- Impor folder koleksi bergaya Mihon, folder gambar, atau arsip CBZ/ZIP. Tampilkan seri, sampul, jumlah bab, pencarian, kategori, favorit, riwayat dan pembaruan. Pemindaian ulang mempertahankan progres untuk jalur yang sama.
- Pilih seri, buka bab atau lanjutkan. Klik, tombol panah, zoom, mode arah baca dan gulir webtoon. Simpan halaman saat berhasil ditampilkan. Terangkan kesalahan file tanpa mengubah komik asli.
- Server MCP stdio hanya mengakses catatan pustaka lewat ID, mendukung pencarian, detail, riwayat, progres dan penanda. Tanpa akses path bebas, kredensial, atau listener jaringan.
- Metadata per pengguna di direktori data OS. Penulisan atomik dengan kunci lintas proses. Nomor halaman mulai dari satu. Jangan hapus sumber saat mengeluarkan seri.
- Verifikasi impor, urutan, sesi ulang, perubahan lintas proses, dan input rusak dengan fixture lokal. Jalankan pengujian GUI dan MCP di host, bangun paket native dan siapkan CI tiga OS. Pisahkan bukti kompilasi dari pengujian runtime.
