#!/bin/sh
# Compile the fixture against the pinned server ABI. Never include the stub in classes.dex.
set -eu
: "${SUWAYOMI:?set SUWAYOMI to the extracted server root}"
: "${ECJ:?set ECJ to the Eclipse compiler JAR}"
: "${ANDROID_JAR:?set ANDROID_JAR to android.jar}"
: "${AAPT2:?set AAPT2 to the Android resource compiler}"
out="$PWD/target/android-fixture"
src="$PWD/tests/android-fixture"
java="$SUWAYOMI/jre/bin/java"
server="$SUWAYOMI/bin/Suwayomi-Server.jar"
mkdir -p "$out"
cd "$out"
"$java" -jar "$ECJ" -1.8 -proc:none -cp "$server:$ANDROID_JAR" -d stubs "$src/HttpSource.java"
"$java" -jar "$ECJ" -1.8 -proc:none -cp "stubs:$server:$ANDROID_JAR" -d classes "$src/Demo.java"
"$java" -cp "$server" com.android.dx.command.dexer.Main --output=classes.dex classes
"$AAPT2" compile --dir "$src/res" -o res.zip
"$AAPT2" link res.zip -I "$ANDROID_JAR" --manifest "$src/AndroidManifest.xml" -o demo.apk
zip -q demo.apk classes.dex
unzip -tq demo.apk
sed -e 's/versionCode="1"/versionCode="2"/' -e 's/versionName="1.4.1"/versionName="1.4.2"/' "$src/AndroidManifest.xml" > AndroidManifest.xml
"$AAPT2" link res.zip -I "$ANDROID_JAR" --manifest AndroidManifest.xml -o update.apk
zip -q update.apk classes.dex
unzip -tq update.apk
