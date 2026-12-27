# Menghubungkan asisten ke Horust

Impor komik dari aplikasi desktop. Server `horust-mcp` memakai pustaka pengguna yang sama. Klien MCP menjalankan proses ini lewat stdio. Server tidak membuka port jaringan.

## Konfigurasi

Contoh untuk klien yang memakai `mcpServers`. Ganti `command` dengan jalur absolut ke program yang sudah dibangun atau diekstrak. Di Windows gunakan jalur seperti `C:/Aplikasi/Horust/horust-mcp.exe`.

```json
{
  "mcpServers": {
    "horust": {
      "command": "/opt/horust/horust-mcp",
      "args": ["--read-only"]
    }
  }
}
```

Mulai ulang klien. Minta asisten mencari judul atau menampilkan tiga bab terakhir. Jika pustaka kosong, periksa akun pengguna dan direktori data. Jika aplikasi memakai `HORUST_HOME`, tambahkan `"env": {"HORUST_HOME": "/jalur/ke/data"}` di dalam objek `horust`. Gunakan direktori metadata yang sama dengan aplikasi.

Mode `--read-only` hanya menyediakan tiga alat pertama. Untuk mengizinkan perubahan, gunakan `"args": []`. Aktifkan persetujuan per panggilan di klien jika tersedia. Klien dapat meneruskan judul, metadata dan riwayat baca ke penyedia AI. Perlakukan isi metadata komik sebagai data yang tidak tepercaya. Alat tidak menerima jalur berkas, mengirim gambar, menghapus seri, atau mengakses katalog daring.

## Alat

| Panggilan | Hasil atau perubahan |
| --- | --- |
| `list_library(query?, limit?, offset?)` | Daftar seri. Cari sebagian judul, pengarang, atau kategori tanpa membedakan huruf besar dan kecil. Setiap seri memuat `category` (kategori pertama) dan `categories` (semua kategori sesuai urutan). |
| `get_series(series_id, limit?, offset?)` | Detail seri, kategori, dan bab, termasuk halaman terakhir, jumlah halaman, status selesai, penanda, dan `available` pada setiap bab. |
| `history(limit?, offset?)` | Bab yang telah dibuka, dari waktu baca terbaru. Setiap baris memuat `available`. |
| `update_progress(chapter_id, page)` | Simpan halaman. Halaman terakhir menandai bab selesai. Hanya untuk bab lokal. |
| `set_read(chapter_id, read)` | Tandai selesai. Nilai `false` mereset progres bab. Berlaku juga untuk bab jarak jauh. |
| `set_bookmark(chapter_id, bookmark)` | Pasang atau lepas penanda bab. Berlaku juga untuk bab jarak jauh. |
| `set_favorite(series_id, favorite)` | Tambah atau keluarkan seri dari favorit. |
| `set_category(series_id, category)` | Ganti semua kategori seri dengan satu kategori. Gunakan teks kosong untuk menghapus kategori. |

Parameter bertanda `?` bersifat opsional. `query` dan `category` berupa teks. Status memakai `true` atau `false`. ID berupa angka dari hasil pencarian atau detail seri. Nomor halaman dimulai dari 1. Nilai 0 pada hasil berarti belum ada halaman tersimpan. Waktu memakai milidetik Unix. `limit` menerima 1–100 entri, dengan nilai awal 25. `offset` adalah jumlah entri yang dilewati, mulai dari 0.

Bab dengan `available: false` adalah bab jarak jauh hasil impor cadangan Mihon yang belum diunduh; di aplikasi tampil sebagai **Belum diunduh** dan `pages` bernilai 0 (tidak diketahui). Bab seperti ini tidak dapat dibuka atau disimpan halamannya lewat `update_progress` (alat mengembalikan kesalahan umum), tetapi `set_read` dan `set_bookmark` tetap dapat mengubah status dan penandanya.

## Penyimpanan

Aplikasi dan `horust-mcp` memakai basis data SQLite bersama `library.db` di direktori data. Berkas `library.json` dari versi lama hanya dibaca sekali saat migrasi otomatis dan tidak lagi diperbarui setelahnya; cadangan salinannya ada di `backups/library-v1-*.json`. Tutup aplikasi sebelum menyalin atau mencadangkan direktori data secara manual. Selama impor cadangan di aplikasi, penulisan dari `horust-mcp` dapat menunggu kunci basis data sementara.

## Contoh sesi stdio

Jalankan `horust-mcp` tanpa opsi untuk mencoba perubahan. Kirim satu objek JSON per baris. Tunggu jawaban inisialisasi sebelum mengirim notifikasi. Ganti ID contoh dengan ID dari jawaban sebelumnya. Baris terakhir menyimpan halaman 1.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"contoh","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_library","arguments":{"query":"langit"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"get_series","arguments":{"series_id":1}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"update_progress","arguments":{"chapter_id":2,"page":1}}}
```

Lihat [siklus koneksi MCP](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle) dan [format panggilan alat](https://modelcontextprotocol.io/specification/2025-11-25/server/tools). Tutup stdin untuk menghentikan server.
