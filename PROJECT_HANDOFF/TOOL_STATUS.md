# Tool status

| Tool id | Pack | Status | Tests | Platform notes |
|---|---|---|---|---|
| about | core | Working sample | 6 tests in tools/core (4 in about.rs, 2 pack tests) | System, icon `star`, pack tier, no file arguments. Imports schema, contract, theme and launch helpers from `ittai-plugin-sdk`, follows live theme changes while open, launches from the dashboard as its own process and exits 0 on window close. |

`cargo xtask new-tool` scaffolds a new pack/tool that depends on
`ittai-plugin-sdk` and compiles its UI module against `ittai-ui`. Checked on a
scratch copy with `cargo check -p ittai-tools-demo --all-targets` and
`cargo test -p ittai-tools-demo`.

## External tools on this machine

Last checked: 2026-12-18 on Ubuntu 26.04.1, GNOME on Wayland (`ittai doctor`).

| External tool | Found | Note |
|---|---|---|
| tesseract | yes | /usr/bin/tesseract, languages eng, osd |
| qpdf | yes | /usr/bin/qpdf |
| gs | yes | /usr/bin/gs |
| pdftoppm | yes | /usr/bin/pdftoppm |
| ffmpeg | yes | /usr/bin/ffmpeg |
| bwrap | yes | /usr/bin/bwrap |
| wl-clipboard | no | `sudo apt install -y wl-clipboard` |
| xclip | no | clipboard X11 option needs xclip or xsel |
| flatpak | yes | /usr/bin/flatpak |
| flatpak-builder | yes | /usr/bin/flatpak-builder |
| mold | yes | /usr/bin/mold |
| sccache | yes | /usr/bin/sccache |
