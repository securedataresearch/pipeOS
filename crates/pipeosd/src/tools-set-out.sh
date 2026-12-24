# Sets the build tools out (#440): PACKED holds the files the list in the
# image names, each already checked; NEW is where they are unpacked; FINAL
# is where NEW is moved to when this is done, and so the place every
# program written here names. Run by pipeosd, as `sh -c`, never by a job.
#
# Alpine's packages are unpacked into NEW/root and are never installed: each
# program is started by the C library's loader that came with them, and
# finds its libraries and headers there and nowhere else, as
# scripts/c-compiler has it on a build machine. So the system underneath
# stays what the image made it.
set -eu
packed=$1 new=$2 final=$3
root=$new/root
mkdir -p "$root" "$new/bin" "$new/parts"
for p in "$packed"/*.apk; do
    [ -f "$p" ] || continue
    tar -xzf "$p" -o -C "$root" 2>/dev/null || { echo "${p##*/} could not be unpacked" >&2; exit 1; }
done
loader=$final/root/lib/ld-musl-x86_64.so.1
libs=$final/root/lib:$final/root/usr/lib
[ -x "$root/lib/ld-musl-x86_64.so.1" ] && [ -x "$root/usr/bin/gcc" ] || { echo "the list names no C compiler" >&2; exit 1; }

# write FILE LIBS PROGRAM [ARGUMENT...]: FILE starts PROGRAM by the loader
write() {
    file=$1 with=$2 program=$3; shift 3
    {
        echo '#!/bin/sh'
        [ -z "${before:-}" ] || echo "$before"
        printf 'exec "%s" --library-path "%s" --argv0 "%s" "%s"' "$loader" "$with" "$program" "$program"
        for a in "$@"; do printf ' "%s"' "$a"; done
        echo ' "$@"'
    } > "$file"
    chmod 0755 "$file"
}
cc1=$(find "$root/usr/libexec/gcc" -name cc1 -type f | head -1)
[ -n "$cc1" ] || { echo "the C compiler is not whole" >&2; exit 1; }
gcc_parts=$final${cc1#"$new"}; gcc_parts=${gcc_parts%/cc1}
# the programs the compiler starts by itself are found in parts first
write "$new/parts/cc1" "$libs" "$gcc_parts/cc1"
write "$new/parts/collect2" "$libs" "$gcc_parts/collect2"
write "$new/parts/as" "$libs" "$final/root/usr/bin/as"
write "$new/parts/ld" "$libs" "$final/root/usr/bin/ld"
for name in cc gcc; do
    write "$new/bin/$name" "$libs" "$final/root/usr/bin/gcc" "-B$final/parts/" "--sysroot=$final/root"
done
write "$new/bin/ar" "$libs" "$final/root/usr/bin/ar"
write "$new/bin/ranlib" "$libs" "$final/root/usr/bin/ranlib"
[ ! -x "$root/usr/bin/make" ] || write "$new/bin/make" "$libs" "$final/root/usr/bin/make"

# Rust, as the Rust project packs it: the compiler, cargo, the standard
# library for this kind of machine, and what `cargo fmt` and `cargo clippy`
# need, which pipeOS's own check of a change runs (scripts/check-build)
for r in "$packed"/rust-*.tar.xz; do
    [ -f "$r" ] || continue
    top=${r##*/}; top=${top%.tar.xz}
    mkdir -p "$new/unpacked" "$new/rust"
    for part in rustc cargo rust-std-x86_64-unknown-linux-musl rustfmt-preview clippy-preview; do
        # by the xz of the list: the system's own cannot read this file
        "$root/lib/ld-musl-x86_64.so.1" --library-path "$root/lib:$root/usr/lib" "$root/usr/bin/xz" -dc "$r" \
            | tar -x -o -C "$new/unpacked" "$top/$part"
        [ -d "$new/unpacked/$top/$part" ] || { echo "${r##*/} could not be unpacked" >&2; exit 1; }
        cp -a "$new/unpacked/$top/$part/." "$new/rust/"
        rm -rf "$new/unpacked/$top"
    done
    rm -rf "$new/unpacked" "$new/rust/manifest.in"
    for name in rustc rustdoc rustfmt clippy-driver; do
        write "$new/bin/$name" "$libs:$final/rust/lib" "$final/rust/bin/$name"
    done
    # `cargo fmt` asks cargo about the checkout, and is told which cargo:
    # the one that started it names the loader
    before="export CARGO=\"$final/bin/cargo\" RUSTFMT=\"$final/bin/rustfmt\""
    write "$new/bin/cargo-fmt" "$libs:$final/rust/lib" "$final/rust/bin/cargo-fmt"
    before=
    # `cargo clippy`, as the Rust project's own cargo-clippy does it. That
    # one looks for clippy-driver beside the program it is, which here is
    # the loader, so it is not used
    cat > "$new/bin/cargo-clippy" <<CLIPPY
#!/bin/sh
[ "\${1:-}" != clippy ] || shift
lints=
for a in "\$@"; do
    shift
    if [ -n "\${after:-}" ]; then lints="\$lints\${a}__CLIPPY_HACKERY__"; else
        if [ "\$a" = -- ]; then after=1; else set -- "\$@" "\$a"; fi
    fi
done
CLIPPY_ARGS=\$lints RUSTC_WORKSPACE_WRAPPER="$final/bin/clippy-driver" exec "$final/bin/cargo" check "\$@"
CLIPPY
    chmod 0755 "$new/bin/cargo-clippy"
    # cargo is told which compiler and linker are the box's, and to build
    # the one C library of pipeOS by its own steps
    before="export RUSTC=\"$final/bin/rustc\" RUSTDOC=\"$final/bin/rustdoc\" AWS_LC_SYS_CMAKE_BUILDER=0
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=\"$final/bin/cc\"
export CC_x86_64_unknown_linux_musl=\"$final/bin/cc\" AR_x86_64_unknown_linux_musl=\"$final/bin/ar\" RANLIB_x86_64_unknown_linux_musl=\"$final/bin/ranlib\""
    write "$new/bin/cargo" "$libs:$final/rust/lib" "$final/rust/bin/cargo"
    before=
done
chmod -R go+rX,go-w "$new"
