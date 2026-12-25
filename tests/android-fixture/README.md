# Uji APK lokal

Ekstensi Android uji ini menyediakan satu seri sintetis dan tiga gambar dari server HTTP milik tes di `127.0.0.1:14601`. Seluruh data Suwayomi berada di folder sementara. Jangan gunakan APK dari luar untuk tes ini. Stub HttpSource hanya dipakai saat kompilasi.

Dari root proyek di macOS atau Linux, gunakan jalur absolut ke paket Suwayomi v2.4.2373 dan alat build berikut. Pengujian di macOS memakai Eclipse ECJ 3.42.0, android.jar 4.1.1.4 dan AAPT2 8.5.2-11315950.

```sh
export SUWAYOMI="/lokasi/paket-yang-diekstrak"
export ECJ="/lokasi/ecj.jar"
export ANDROID_JAR="/lokasi/android.jar"
export AAPT2="/lokasi/aapt2"
sh tests/android-fixture/build.sh
export MIHON_TEST_APK="$PWD/target/android-fixture/demo.apk"
export MIHON_TEST_ARCHIVE="/lokasi/arsip-resmi-suwayomi.tar.gz"
cargo test --locked --test suwayomi -- --include-ignored
```

Tes memverifikasi pemasangan server, pemasangan APK, pencarian, pengunduhan, pembacaan offline, pemulihan sesi lokal, progres yang tersimpan dan pelepasan APK. Tes rutin `cargo test --locked` hanya memakai server tiruan dan tidak memerlukan perangkat Android atau Java.
