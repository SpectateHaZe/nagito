#!/usr/bin/env bash
# Builds native/build/libnagito_rp.{dll,dylib,so} and copies it (plus non-system DLLs on Windows) to $1.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="${1:-$here/build}"
mkdir -p "$out"

case "$(uname -s)" in
MINGW*|MSYS*)
	export MSYSTEM=UCRT64 PATH=/ucrt64/bin:/usr/bin:$PATH
	cmake -S "$here" -B "$here/build" -G Ninja -DCMAKE_BUILD_TYPE=Release >/dev/null
	cmake --build "$here/build" --target nagito_rp
	cp -u "$here/build/libnagito_rp.dll" "$out/"
	# copy every non-system DLL it depends on
	ldd "$here/build/libnagito_rp.dll" | awk 'tolower($3) !~ /\/windows\// && $3 ~ /^\// {print $3}' | sort -u | xargs -r -I{} cp -u {} "$out/"
	;;
Darwin)
	brew_prefix="${HOMEBREW_PREFIX:-}"
	if [[ -z "$brew_prefix" ]] && command -v brew >/dev/null 2>&1; then
		brew_prefix="$(brew --prefix)"
	elif [[ -z "$brew_prefix" ]]; then
		if [[ -d /opt/homebrew ]]; then brew_prefix=/opt/homebrew; else brew_prefix=/usr/local; fi
	fi
	export PATH="$brew_prefix/bin:$PATH"
	cmake_args=(-S "$here" -B "$here/build" -DCMAKE_BUILD_TYPE=Release)
	if command -v ninja >/dev/null 2>&1; then
		cmake_args+=(-G Ninja)
	fi
	prefix_paths=("$brew_prefix")
	pkg_paths=("$brew_prefix/lib/pkgconfig")
	if [[ -d "$brew_prefix/opt/openssl@3" ]]; then
		ossl="$brew_prefix/opt/openssl@3"
		prefix_paths=("$ossl" "${prefix_paths[@]}")
		pkg_paths=("$ossl/lib/pkgconfig" "${pkg_paths[@]}")
		cmake_args+=(
			"-DOPENSSL_ROOT_DIR=$ossl"
			"-DOPENSSL_INCLUDE_DIR=$ossl/include"
			"-DOPENSSL_CRYPTO_LIBRARY=$ossl/lib/libcrypto.dylib"
			"-DOPENSSL_SSL_LIBRARY=$ossl/lib/libssl.dylib"
		)
	fi
	if [[ -d "$brew_prefix/opt/protobuf@29" ]]; then
		export PATH="$brew_prefix/opt/protobuf@29/bin:$PATH"
		prefix_paths+=("$brew_prefix/opt/protobuf@29")
	fi
	if [[ -d "$brew_prefix/opt/ffmpeg/include" ]]; then
		export CPATH="$brew_prefix/opt/ffmpeg/include${CPATH:+:$CPATH}"
	fi
	export PKG_CONFIG_PATH="$(IFS=:; echo "${pkg_paths[*]}")${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
	cmake_args+=("-DCMAKE_PREFIX_PATH=$(IFS=';'; echo "${prefix_paths[*]}")")
	cmake "${cmake_args[@]}" >/dev/null
	cmake --build "$here/build" --target nagito_rp --parallel
	cp -f "$here/build/libnagito_rp.dylib" "$out/"
	;;
*)
	cmake_args=(-S "$here" -B "$here/build" -DCMAKE_BUILD_TYPE=Release)
	if command -v ninja >/dev/null 2>&1; then
		cmake_args+=(-G Ninja)
	fi
	cmake "${cmake_args[@]}" >/dev/null
	cmake --build "$here/build" --target nagito_rp --parallel
	cp -f "$here/build/libnagito_rp.so" "$out/"
	;;
esac
