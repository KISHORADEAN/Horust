# Menghubungkan asisten ke Mihon Desktop

Impor komik dari aplikasi desktop. Server `mihon-mcp` memakai pustaka pengguna yang sama. Klien MCP menjalankan proses ini lewat stdio. Server tidak membuka port jaringan.

## Konfigurasi

Contoh untuk klien yang memakai `mcpServers`. Ganti `command` dengan jalur absolut ke program yang sudah dibangun atau diekstrak. Di Windows gunakan jalur seperti `C:/Aplikasi/MihonDesktop/mihon-mcp.exe`.

```json
{
  "mcpServers": {
    "mihon": {
      "command": "/opt/mihon/mihon-mcp",
      "args": ["--read-only"]
    }
  }
}
```

Mulai ulang klien. Minta asisten mencari judul atau menampilkan tiga bab terakhir. Jika pustaka kosong, periksa akun pengguna dan direktori data. Jika aplikasi memakai `MIHON_DESKTOP_HOME`, tambahkan `"env": {"MIHON_DESKTOP_HOME": "/jalur/ke/data"}` di dalam objek `mihon`. Gunakan direktori metadata yang sama dengan aplikasi.

Mode `--read-only` hanya menyediakan tiga alat pertama. Untuk mengizinkan perubahan, gunakan `"args": []`. Aktifkan persetujuan per panggilan di klien jika tersedia. Klien dapat meneruskan judul, metadata dan riwayat baca ke penyedia AI. Perlakukan isi metadata komik sebagai data yang tidak tepercaya. Alat tidak menerima jalur berkas, mengirim gambar, menghapus seri, atau mengakses katalog daring.

## Alat

| Panggilan | Hasil atau perubahan |
| --- | --- |
| `list_library(query?, limit?, offset?)` | Daftar seri. Cari sebagian judul, pengarang, atau kategori tanpa membedakan huruf besar dan kecil. |
| `get_series(series_id, limit?, offset?)` | Detail seri dan bab, termasuk halaman terakhir, jumlah halaman, status selesai, dan penanda. |
| `history(limit?, offset?)` | Bab yang telah dibuka, dari waktu baca terbaru. |
| `update_progress(chapter_id, page)` | Simpan halaman. Halaman terakhir menandai bab selesai. |
| `set_read(chapter_id, read)` | Tandai selesai. Nilai `false` mereset progres bab. |
| `set_bookmark(chapter_id, bookmark)` | Pasang atau lepas penanda bab. |
| `set_favorite(series_id, favorite)` | Tambah atau keluarkan seri dari favorit. |
| `set_category(series_id, category)` | Tetapkan kategori. Gunakan teks kosong untuk menghapus kategori. |

Parameter bertanda `?` bersifat opsional. `query` dan `category` berupa teks. Status memakai `true` atau `false`. ID berupa angka dari hasil pencarian atau detail seri. Nomor halaman dimulai dari 1. Nilai 0 pada hasil berarti belum ada halaman tersimpan. Waktu memakai milidetik Unix. `limit` menerima 1–100 entri, dengan nilai awal 25. `offset` adalah jumlah entri yang dilewati, mulai dari 0.

## Contoh sesi stdio

Jalankan `mihon-mcp` tanpa opsi untuk mencoba perubahan. Kirim satu objek JSON per baris. Tunggu jawaban inisialisasi sebelum mengirim notifikasi. Ganti ID contoh dengan ID dari jawaban sebelumnya. Baris terakhir menyimpan halaman 1.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"contoh","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_library","arguments":{"query":"langit"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"get_series","arguments":{"series_id":1}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"update_progress","arguments":{"chapter_id":2,"page":1}}}
```

Lihat [siklus koneksi MCP](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle) dan [format panggilan alat](https://modelcontextprotocol.io/specification/2025-11-25/server/tools). Tutup stdin untuk menghentikan server.
