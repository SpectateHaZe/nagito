#!/usr/bin/env bash
# Packages nagito into dist/nagito.app on macOS.
# Pass --skip-build to package an already-built target/release/nagito binary.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

if [[ "${1:-}" != "--skip-build" ]]; then
	cargo build --release
fi

app="$root/dist/nagito.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks" "$app/Contents/Resources"

cp "$root/target/release/nagito" "$app/Contents/MacOS/nagito"
cp "$root/native/build/libnagito_rp.dylib" "$app/Contents/Frameworks/libnagito_rp.dylib"
chmod +x "$app/Contents/MacOS/nagito"

install_name_tool -id "@rpath/libnagito_rp.dylib" "$app/Contents/Frameworks/libnagito_rp.dylib"
install_name_tool -add_rpath "@executable_path/../Frameworks" "$app/Contents/MacOS/nagito" 2>/dev/null || true

# If dylibbundler is installed (`brew install dylibbundler`), bundle Homebrew dylibs for portability.
if command -v dylibbundler >/dev/null 2>&1; then
	dylibbundler -od -b \
		-x "$app/Contents/MacOS/nagito" \
		-x "$app/Contents/Frameworks/libnagito_rp.dylib" \
		-d "$app/Contents/Frameworks" \
		-p "@executable_path/../Frameworks/"
else
	echo "Note: dylibbundler not found; nagito.app links Homebrew libraries in place. Install dylibbundler for a portable bundle."
fi

cat > "$app/Contents/Info.plist" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleExecutable</key>
	<string>nagito</string>
	<key>CFBundleIdentifier</key>
	<string>com.nagito.app</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>nagito</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>0.1.0</string>
	<key>CFBundleVersion</key>
	<string>1</string>
	<key>LSMinimumSystemVersion</key>
	<string>12.0</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSCameraUsageDescription</key>
	<string>nagito uses camera access to display HDMI capture cards.</string>
	<key>NSMicrophoneUsageDescription</key>
	<string>nagito uses microphone access for capture-card audio and DualSense voice chat.</string>
	<key>NSLocalNetworkUsageDescription</key>
	<string>nagito scans your local network to discover and stream from your PlayStation 5.</string>
</dict>
</plist>
EOF

codesign --force --deep --sign - "$app"
echo "Created $app"
