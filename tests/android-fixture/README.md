# Local APK test

This test Android extension provides one synthetic series and three images from the test's HTTP server at `127.0.0.1:14601`. All Suwayomi data lives in a temporary folder. Do not use an APK from outside for this test. The stub HttpSource is only used at compile time.

From the project root on macOS or Linux, use absolute paths to the Suwayomi v2.4.2373 package and the build tools below. The macOS test uses Eclipse ECJ 3.42.0, android.jar 4.1.1.4, and AAPT2 8.5.2-11315950.

```sh
export SUWAYOMI="/path/to/extracted/package"
export ECJ="/path/to/ecj.jar"
export ANDROID_JAR="/path/to/android.jar"
export AAPT2="/path/to/aapt2"
sh tests/android-fixture/build.sh
export HORUST_TEST_APK="$PWD/target/android-fixture/demo.apk"
export HORUST_TEST_ARCHIVE="/path/to/suwayomi-archive.tar.gz"
cargo test --locked --test suwayomi --test repository -- --include-ignored
```

The test verifies server installation, APK installation, search, download, offline reading, local session recovery, saved progress, and APK removal. The regular `cargo test --locked` run only uses a mock server and does not require an Android device or Java.


The script builds two APKs from the same source, `demo.apk` version 1.4.1 and `update.apk` version 1.4.2. The repository test creates a temporary index on loopback, tests confirmation when the source changes, installs and updates packages, then checks repository storage after the server restarts. The test also checks that removing a repository keeps installed packages.
