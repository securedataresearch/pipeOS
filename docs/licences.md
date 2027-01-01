# Licences of what a release carries

pipeOS's own code is under Apache-2.0 (`LICENSE`, `NOTICE`; #706). This is
what else is in a release, under which licence, and whether it can sit
beside ours. Read on 2027-01-01 from the packages and libraries
themselves: each Alpine package states its licence in its own
description, each library in its `Cargo.toml`. It is a reading by the
people who build pipeOS, not a lawyer's opinion.

When a lock or `vendor/` changes, this page is read again.

## The short of it

- **Nothing found stops a release under Apache-2.0.** Our programs are
  built only from libraries under permissive licences (37 in `vendor/`,
  and Alpine's C library, musl, under MIT). No GPL or LGPL code is built
  into `pipeosd`, `pipeos` or any other program of ours.
- **The system image holds programs under the GPL and LGPL**, the kernel,
  GRUB, BusyBox and Bash among them. Each is a program or library of its
  own, unchanged, as Alpine built it, beside ours on one disk. That is
  allowed, and it leaves duties, which are below.
- **Nothing in the image is under a licence that forbids passing it on**:
  no firmware files, no processor microcode, nothing "for evaluation".
- Claude Code and pipe are **not in a release**. A box fetches each from
  its publisher when an Owner turns it on.

## What the GPL programs ask of whoever hands out a release

1. **A copy of the licence goes with the programs.** The image carries
   them under `/usr/share/licenses` (since 2026.12.16): ours, those of
   the libraries built into our programs, the texts of the GNU licences
   and the others many packages share, the licence of each package for
   which Alpine publishes one, and `PACKAGES`, which the build writes: a
   line for every package with the licence Alpine states and the place of
   its source. `scripts/check-image` has the row. Not carried: the
   copyright notice of each package under MIT, BSD or ISC for which
   Alpine publishes no licence file; those are in its source, which
   `PACKAGES` names.
2. **The source is offered.** A release points at Alpine for the sources
   of its packages (decided 2026-12-24, #690), and that is enough
   (decided 2027-01-01, #706).
3. **GPL version 3, on a box that is sold.** GRUB, `bash`, `coreutils`,
   `findutils`, `grep`, `sed`, `gawk`, `nano`, `rsync`, `samba`,
   `util-linux` and a few libraries are under version 3, which says that
   whoever sells a device with them must let its owner put changed
   versions on it. A box's owner can write any system onto a stick and
   start from that, since Secure Boot is off, and that is enough
   (decided 2027-01-01, #706). It is looked at again if Secure Boot is
   ever switched on.

## Built into our programs: `vendor/`

Every one offers a permissive licence. None is GPL or LGPL. (`r-efi`
offers LGPL as one of three; it is taken under Apache-2.0.)

| Library | Licence, from its `Cargo.toml` | Taken under |
|---|---|---|
| `arrayvec` | MIT OR Apache-2.0 | Apache-2.0 |
| `aws-lc-rs` | ISC AND (Apache-2.0 OR ISC) | ISC, and Apache-2.0 |
| `aws-lc-sys` | ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0) | all of them: ISC, Apache-2.0, MIT, BSD-3-Clause (each for its own files) |
| `blake3` | CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception | Apache-2.0 |
| `cc` | MIT OR Apache-2.0 | Apache-2.0 |
| `cfg-if` | MIT OR Apache-2.0 | Apache-2.0 |
| `cmake` | MIT OR Apache-2.0 | Apache-2.0 |
| `constant_time_eq` | CC0-1.0 OR MIT-0 OR Apache-2.0 | Apache-2.0 |
| `cpufeatures` | MIT OR Apache-2.0 | Apache-2.0 |
| `dunce` | CC0-1.0 OR MIT-0 OR Apache-2.0 | Apache-2.0 |
| `find-msvc-tools` | MIT OR Apache-2.0 | Apache-2.0 |
| `fs_extra` | MIT | MIT |
| `getrandom` | MIT OR Apache-2.0 | Apache-2.0 |
| `itoa` | MIT OR Apache-2.0 | Apache-2.0 |
| `jobserver` | MIT OR Apache-2.0 | Apache-2.0 |
| `libc` | MIT OR Apache-2.0 | Apache-2.0 |
| `memchr` | Unlicense OR MIT | MIT |
| `once_cell` | MIT OR Apache-2.0 | Apache-2.0 |
| `pkg-config` | MIT OR Apache-2.0 | Apache-2.0 |
| `proc-macro2` | MIT OR Apache-2.0 | Apache-2.0 |
| `quote` | MIT OR Apache-2.0 | Apache-2.0 |
| `r-efi` | MIT OR Apache-2.0 OR LGPL-2.1-or-later | Apache-2.0 |
| `rustls-pki-types` | MIT OR Apache-2.0 | Apache-2.0 |
| `rustls-webpki` | ISC | ISC |
| `rustls` | Apache-2.0 OR ISC OR MIT | Apache-2.0 |
| `rustversion` | MIT OR Apache-2.0 | Apache-2.0 |
| `serde` | MIT OR Apache-2.0 | Apache-2.0 |
| `serde_core` | MIT OR Apache-2.0 | Apache-2.0 |
| `serde_derive` | MIT OR Apache-2.0 | Apache-2.0 |
| `serde_json` | MIT OR Apache-2.0 | Apache-2.0 |
| `shlex` | MIT OR Apache-2.0 | Apache-2.0 |
| `subtle` | BSD-3-Clause | BSD-3-Clause |
| `syn` | MIT OR Apache-2.0 | Apache-2.0 |
| `unicode-ident` | (MIT OR Apache-2.0) AND Unicode-3.0 | Apache-2.0, and Unicode-3.0 for its tables |
| `untrusted` | ISC | ISC |
| `zeroize` | Apache-2.0 OR MIT | Apache-2.0 |
| `zmij` | MIT | MIT |

In the dashboard: the font Cantarell, under the SIL Open Font License
1.1, with its licence beside it (`crates/pipeos/src/web/look/`). The
licence allows embedding it in a program.

## In the system image: `image/packages.lock`

208 packages from 128 sources.

| Source | Packages from it | Licence, as Alpine states it | Beside Apache-2.0 |
|---|---|---|---|
| `acl` | `acl`, `acl-libs` | LGPL-2.1-or-later AND GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `alpine-base` | `alpine-base`, `alpine-release` | MIT | permissive |
| `alpine-baselayout` | `alpine-baselayout`, `alpine-baselayout-data` | GPL-2.0-only | GPL: a program of its own, beside ours |
| `alpine-conf` | `alpine-conf` | MIT | permissive |
| `alpine-keys` | `alpine-keys` | MIT | permissive |
| `apk-tools` | `apk-tools`, `libapk` | GPL-2.0-only | GPL: a program of its own, beside ours |
| `attr` | `libattr` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `avahi` | `avahi-libs` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `bash` | `bash` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `bat` | `bat` | Apache-2.0 | permissive |
| `bridge` | `bridge` | GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `brotli` | `brotli-libs` | MIT | permissive |
| `busybox` | `busybox`, `busybox-binsh`, `busybox-mdev-openrc`, `busybox-openrc`, `busybox-suid`, `ssl_client` | GPL-2.0-only | GPL: a program of its own, beside ours |
| `bzip2` | `libbz2` | bzip2-1.0.6 | permissive |
| `c-ares` | `c-ares` | MIT | permissive |
| `ca-certificates` | `ca-certificates`, `ca-certificates-bundle` | MPL-2.0 AND MIT | MPL: its files stay under it |
| `chrony` | `chrony`, `chrony-common`, `chrony-openrc` | GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `coreutils` | `coreutils`, `coreutils-env`, `coreutils-fmt`, `coreutils-sha512sum` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `cryptsetup` | `cryptsetup`, `cryptsetup-libs`, `cryptsetup-openrc` | GPL-2.0-or-later WITH cryptsetup-OpenSSL-exception | GPL: a program of its own, beside ours |
| `cups` | `cups-libs` | Apache-2.0 | permissive |
| `curl` | `curl`, `libcurl` | curl | permissive |
| `cyrus-sasl` | `libsasl` | BSD-3-Clause-Attribution AND BSD-4-Clause | permissive |
| `dbus` | `dbus-libs` | AFL-2.1 OR GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `device-mapper` | `device-mapper-libs` | GPL-2.0-or-later AND LGPL-2.1-or-later | GPL: a program of its own, beside ours |
| `diffutils` | `diffutils` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `dnsmasq` | `dnsmasq`, `dnsmasq-common`, `dnsmasq-openrc` | GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `doas` | `doas` | ISC | permissive |
| `e2fsprogs` | `e2fsprogs`, `e2fsprogs-extra`, `e2fsprogs-libs`, `libcom_err` | GPL-2.0-or-later AND LGPL-2.0-or-later AND BSD-3-Clause AND MIT | GPL: a program of its own, beside ours |
| `expat` | `libexpat` | MIT | permissive |
| `fd` | `fd` | MIT Apache-2.0 | permissive |
| `file` | `file`, `libmagic` | BSD-2-Clause | permissive |
| `findutils` | `findutils` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `fzf` | `fzf`, `fzf-bash-plugin`, `fzf-vim` | MIT | permissive |
| `gawk` | `gawk` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `gcc` | `libgcc`, `libstdc++` | GPL-2.0-or-later AND LGPL-2.1-or-later | GPL: a program of its own, beside ours |
| `gdbm` | `gdbm` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `gettext` | `libintl` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `git` | `git`, `git-init-template`, `git-perl`, `perl-git` | GPL-2.0-only | GPL: a program of its own, beside ours |
| `github-cli` | `github-cli` | MIT | permissive |
| `gmp` | `gmp` | LGPL-3.0-or-later OR GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `gnutls` | `gnutls` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `grep` | `grep` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `htop` | `htop` | GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `icu` | `icu-data-en`, `icu-libs` | ICU | permissive |
| `ifupdown-ng` | `ifupdown-ng` | ISC | permissive |
| `jansson` | `jansson` | MIT | permissive |
| `jemalloc` | `jemalloc` | BSD-2-Clause | permissive |
| `jq` | `jq` | MIT | permissive |
| `json-c` | `json-c` | MIT | permissive |
| `kmod` | `kmod`, `kmod-libs` | GPL-2.0-or-later; LGPL-2.1-or-later | GPL: a program of its own, beside ours |
| `lddtree` | `lddtree` | GPL-2.0-only | GPL: a program of its own, beside ours |
| `less` | `less` | GPL-3.0-or-later OR BSD-2-Clause | permissive (a choice is offered) |
| `libcap` | `libcap2` | BSD-3-Clause OR GPL-2.0-only | permissive (a choice is offered) |
| `libeconf` | `libeconf` | MIT | permissive |
| `libedit` | `libedit` | BSD-3-Clause | permissive |
| `libevent` | `libevent` | BSD-3-Clause | permissive |
| `libffi` | `libffi` | MIT | permissive |
| `libgit2` | `libgit2` | GPL-2.0-only WITH GCC-exception-2.0 | GPL: a program of its own, beside ours |
| `libidn2` | `libidn2` | GPL-2.0-or-later OR LGPL-3.0-or-later | GPL: a program of its own, beside ours |
| `libmnl` | `libmnl` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `libnftnl` | `libnftnl` | GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `libnvme` | `libnvme`, `libnvmemi` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `libpsl` | `libpsl` | MIT | permissive |
| `libseccomp` | `libseccomp` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `libssh2` | `libssh2` | BSD-3-Clause | permissive |
| `libtasn1` | `libtasn1` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `libunistring` | `libunistring` | GPL-2.0-or-later OR LGPL-3.0-or-later | GPL: a program of its own, beside ours |
| `liburing` | `liburing` | LGPL-2.1-or-later OR MIT | permissive (a choice is offered) |
| `linux-firmware` | `linux-firmware-none` | custom | an empty package: it holds no firmware (see `docs/releases.md`) |
| `linux-lts` | `linux-lts` | GPL-2.0-only | GPL: a program of its own, beside ours |
| `linux-pam` | `linux-pam` | BSD-3-Clause | permissive |
| `llhttp` | `llhttp` | MIT | permissive |
| `lmdb` | `lmdb` | OLDAP-2.8 | permissive |
| `lsof` | `lsof` | custom (Purdue) | permissive: use and pass on freely, keep the notice, do not claim to have written it |
| `lz4` | `lz4-libs` | BSD-2-Clause AND GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `mdev-conf` | `mdev-conf` | MIT | permissive |
| `mkinitfs` | `mkinitfs` | GPL-2.0-only | GPL: a program of its own, beside ours |
| `mpdecimal` | `mpdecimal` | BSD-2-Clause | permissive |
| `musl` | `musl`, `musl-utils` | MIT; MIT AND BSD-2-Clause AND GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `nano` | `nano` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `ncdu` | `ncdu` | MIT | permissive |
| `ncurses` | `libncursesw`, `libpanelw`, `ncurses-terminfo-base` | X11 | permissive |
| `nettle` | `nettle` | GPL-2.0-or-later OR LGPL-3.0-or-later | GPL: a program of its own, beside ours |
| `nftables` | `nftables`, `nftables-openrc` | GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `nftables-vim` | `nftables-vim` | MIT | permissive |
| `nghttp2` | `nghttp2-libs` | MIT | permissive |
| `nvme-cli` | `nvme-cli` | GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `oniguruma` | `oniguruma` | BSD-2-Clause | permissive |
| `openldap` | `libldap` | OLDAP-2.8 | permissive |
| `openrc` | `openrc`, `openrc-user` | BSD-2-Clause | permissive |
| `openssh` | `openssh`, `openssh-client-common`, `openssh-client-default`, `openssh-keygen`, `openssh-server`, `openssh-server-common`, `openssh-server-common-openrc`, `openssh-sftp-server` | SSH-OpenSSH | permissive |
| `openssl` | `libcrypto3`, `libssl3`, `openssl` | Apache-2.0 | permissive |
| `p11-kit` | `p11-kit` | BSD-3-Clause | permissive |
| `parallel` | `parallel` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `pax-utils` | `scanelf` | GPL-2.0-only | GPL: a program of its own, beside ours |
| `pcre2` | `pcre2` | BSD-3-Clause | permissive |
| `perl` | `perl` | Artistic-1.0-Perl OR GPL-1.0-or-later | permissive (a choice is offered) |
| `perl-error` | `perl-error` | GPL-1.0-or-later OR Artistic-1.0-Perl | permissive (a choice is offered) |
| `pixman` | `pixman` | MIT | permissive |
| `popt` | `popt` | MIT | permissive |
| `pv` | `pv` | Artistic-2.0 | permissive |
| `python3` | `pyc`, `python3`, `python3-pyc`, `python3-pycache-pyc0` | PSF-2.0 | permissive |
| `python3-extra` | `python3-ndbm` | PSF-2.0 | permissive |
| `readline` | `readline` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `ripgrep` | `ripgrep` | MIT OR Unlicense | permissive (a choice is offered) |
| `rsync` | `rsync`, `rsync-openrc` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `samba` | `ldb`, `libauth-samba`, `libwbclient`, `samba-client-libs`, `samba-common`, `samba-common-server-libs`, `samba-common-tools`, `samba-libs`, `samba-server`, `samba-server-openrc`, `samba-util-libs` | GPL-3.0-or-later AND LGPL-3.0-or-later | GPL: a program of its own, beside ours |
| `sed` | `sed` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `skalibs` | `skalibs-libs` | ISC | permissive |
| `smartmontools` | `smartmontools`, `smartmontools-openrc` | GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `sqlite` | `sqlite`, `sqlite-libs` | blessing (public domain) | permissive |
| `talloc` | `talloc` | LGPL-3.0-or-later | LGPL: a library of its own, beside ours |
| `tdb` | `tdb-libs` | LGPL-3.0-or-later | LGPL: a library of its own, beside ours |
| `tevent` | `tevent` | LGPL-3.0-or-later | LGPL: a library of its own, beside ours |
| `tmux` | `tmux` | ISC | permissive |
| `tpm2-tools` | `tpm2-tools` | BSD-2-Clause | permissive |
| `tpm2-tss` | `tpm2-tss-esys`, `tpm2-tss-fapi`, `tpm2-tss-mu`, `tpm2-tss-rc`, `tpm2-tss-sys`, `tpm2-tss-tcti-device`, `tpm2-tss-tctildr` | BSD-2-Clause | permissive |
| `tree` | `tree` | GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `tzdata` | `tzdata` | Public-Domain | permissive |
| `unzip` | `unzip` | Info-ZIP | permissive |
| `util-linux` | `libblkid`, `libfdisk`, `libmount`, `libsmartcols`, `libuuid`, `partx`, `setarch`, `sfdisk`, `util-linux-misc` | BSD-3-Clause; GPL-1.0-or-later; GPL-2.0-or-later; GPL-3.0-or-later AND GPL-2.0-or-later AND GPL-2.0-only AND GPL-1.0-only AND LGPL-2.1-or-later AND BSD-1-Clause AND BSD-3-Clause AND BSD-4-Clause-UC AND MIT AND Public-Domain; LGPL-2.1-or-later | GPL: a program of its own, beside ours |
| `utmps` | `utmps-libs` | ISC | permissive |
| `vim` | `vim`, `vim-common`, `xxd` | Vim | permissive |
| `xxhash` | `libxxhash` | BSD-2-Clause | permissive |
| `xz` | `xz-libs` | GPL-2.0-or-later AND 0BSD AND Public-Domain AND LGPL-2.1-or-later | GPL: a program of its own, beside ours |
| `zip` | `zip` | Info-ZIP | permissive |
| `zlib` | `zlib` | Zlib | permissive |
| `zstd` | `zstd`, `zstd-libs` | BSD-3-Clause OR GPL-2.0-or-later | permissive (a choice is offered) |

## On the build machine only: `image/tools.lock`

These make the image and start it in the checks. One of them is in a
release all the same: GRUB (GPL-3.0-or-later), which the build puts on
the stick and a box hands to machines that start from the network. 69 packages from 49 sources.

| Source | Packages from it | Licence, as Alpine states it | Beside Apache-2.0 |
|---|---|---|---|
| `apk-tools` | `apk-tools`, `libapk` | GPL-2.0-only | GPL: a program of its own, beside ours |
| `binutils` | `binutils` | GPL-2.0-or-later AND LGPL-2.1-or-later AND BSD-3-Clause | GPL: a program of its own, beside ours |
| `brotli` | `brotli-libs` | MIT | permissive |
| `busybox` | `busybox`, `busybox-binsh`, `ssl_client` | GPL-2.0-only | GPL: a program of its own, beside ours |
| `ca-certificates` | `ca-certificates-bundle` | MPL-2.0 AND MIT | MPL: its files stay under it |
| `cryptsetup` | `cryptsetup-libs` | GPL-2.0-or-later WITH cryptsetup-OpenSSL-exception | GPL: a program of its own, beside ours |
| `device-mapper` | `device-mapper-libs` | GPL-2.0-or-later AND LGPL-2.1-or-later | GPL: a program of its own, beside ours |
| `dosfstools` | `dosfstools` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `e2fsprogs` | `e2fsprogs`, `e2fsprogs-libs`, `libcom_err` | GPL-2.0-or-later AND LGPL-2.0-or-later AND BSD-3-Clause AND MIT | GPL: a program of its own, beside ours |
| `edk2` | `ovmf` | BSD-2-Clause-Patent and MIT | permissive |
| `gcc` | `gcc`, `libatomic`, `libgcc`, `libgcc-static`, `libgomp`, `libstdc++` | GPL-2.0-or-later AND LGPL-2.1-or-later | GPL: a program of its own, beside ours |
| `gettext` | `libintl` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `glib` | `glib` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `gmp` | `gmp` | LGPL-3.0-or-later OR GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `gnutls` | `gnutls` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `grub` | `grub`, `grub-efi` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `isl26` | `isl26` | MIT | permissive |
| `jansson` | `jansson` | MIT | permissive |
| `json-c` | `json-c` | MIT | permissive |
| `json-glib` | `json-glib` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `kmod` | `kmod`, `kmod-libs` | GPL-2.0-or-later; LGPL-2.1-or-later | GPL: a program of its own, beside ours |
| `lddtree` | `lddtree` | GPL-2.0-only | GPL: a program of its own, beside ours |
| `libeconf` | `libeconf` | MIT | permissive |
| `libffi` | `libffi` | MIT | permissive |
| `libidn2` | `libidn2` | GPL-2.0-or-later OR LGPL-3.0-or-later | GPL: a program of its own, beside ours |
| `libseccomp` | `libseccomp` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `libtasn1` | `libtasn1` | LGPL-2.1-or-later | LGPL: a library of its own, beside ours |
| `libtpms` | `libtpms` | BSD-3-Clause | permissive |
| `libunistring` | `libunistring` | GPL-2.0-or-later OR LGPL-3.0-or-later | GPL: a program of its own, beside ours |
| `lz4` | `lz4-libs` | BSD-2-Clause AND GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `lzo` | `lzo` | GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `mdev-conf` | `mdev-conf` | MIT | permissive |
| `mkinitfs` | `mkinitfs` | GPL-2.0-only | GPL: a program of its own, beside ours |
| `mpc1` | `mpc1` | LGPL-3.0-or-later | LGPL: a library of its own, beside ours |
| `mpfr4` | `mpfr4` | LGPL-3.0-or-later | LGPL: a library of its own, beside ours |
| `mtools` | `mtools` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `musl` | `musl`, `musl-dev` | MIT | permissive |
| `ncurses` | `libncursesw`, `ncurses-terminfo-base` | X11 | permissive |
| `nettle` | `nettle` | GPL-2.0-or-later OR LGPL-3.0-or-later | GPL: a program of its own, beside ours |
| `openssl` | `libcrypto3`, `libssl3` | Apache-2.0 | permissive |
| `p11-kit` | `p11-kit` | BSD-3-Clause | permissive |
| `pax-utils` | `scanelf` | GPL-2.0-only | GPL: a program of its own, beside ours |
| `pcre2` | `pcre2` | BSD-3-Clause | permissive |
| `squashfs-tools` | `squashfs-tools` | GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `swtpm` | `swtpm` | BSD-3-Clause | permissive |
| `util-linux` | `libblkid`, `libfdisk`, `libmount`, `libsmartcols`, `libuuid`, `sfdisk` | BSD-3-Clause; GPL-1.0-or-later; LGPL-2.1-or-later | GPL: a program of its own, beside ours |
| `xz` | `xz-libs` | GPL-2.0-or-later AND 0BSD AND Public-Domain AND LGPL-2.1-or-later | GPL: a program of its own, beside ours |
| `zlib` | `zlib` | Zlib | permissive |
| `zstd` | `zstd-libs` | BSD-3-Clause OR GPL-2.0-or-later | permissive (a choice is offered) |

## What a box fetches later

| What | From | Licence | In a release |
|---|---|---|---|
| Claude Code | Anthropic (`downloads.claude.ai`) | Anthropic's own terms; not open source | no: fetched by the box when an Owner turns the assistant on, used under the office's own agreement with Anthropic |
| pipe | `pipe.online`, `release.pipeterminal.com` | ours | no: fetched when an Owner turns the board on |
| The build tools, `image/build-tools.lock` | Alpine, and Rust's own site | as below; Rust is MIT or Apache-2.0 | no: fetched by a box that builds |

| Source | Packages from it | Licence, as Alpine states it | Beside Apache-2.0 |
|---|---|---|---|
| `binutils` | `binutils` | GPL-2.0-or-later AND LGPL-2.1-or-later AND BSD-3-Clause | GPL: a program of its own, beside ours |
| `gcc` | `gcc`, `libatomic`, `libgcc`, `libgcc-static`, `libgomp`, `libstdc++` | GPL-2.0-or-later AND LGPL-2.1-or-later | GPL: a program of its own, beside ours |
| `gmp` | `gmp` | LGPL-3.0-or-later OR GPL-2.0-or-later | GPL: a program of its own, beside ours |
| `isl26` | `isl26` | MIT | permissive |
| `jansson` | `jansson` | MIT | permissive |
| `make` | `make` | GPL-3.0-or-later | GPL: a program of its own, beside ours |
| `mpc1` | `mpc1` | LGPL-3.0-or-later | LGPL: a library of its own, beside ours |
| `mpfr4` | `mpfr4` | LGPL-3.0-or-later | LGPL: a library of its own, beside ours |
| `musl` | `musl`, `musl-dev` | MIT | permissive |
| `xz` | `xz`, `xz-libs` | GPL-2.0-or-later AND 0BSD AND Public-Domain AND LGPL-2.1-or-later | GPL: a program of its own, beside ours |
| `zlib` | `zlib` | Zlib | permissive |
| `zstd` | `zstd-libs` | BSD-3-Clause OR GPL-2.0-or-later | permissive (a choice is offered) |
