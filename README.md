# secondlook

Exposure, color and contrast feedback with frame comparison for photographers and videographers.

## Idea

- Suggests tweaks for a shot (exposure, white balance/warmth, contrast, and more).
- Lets you compare two frames side by side in a separate view.

## Stack

- Rust + `eframe` / `egui` for the native desktop UI
- `image` for decoding and basic frame metrics
- `rfd` for native file dialogs

## Run from source

Requires Rust (`rustup`, stable MSVC toolchain) and Microsoft C++ Build Tools.

```sh
cargo run --release
```

## Build Windows executable

```sh
cargo build --release
```

The binary is written to `target/release/secondlook.exe`.
