# maia puzzles

Offline chess puzzle trainer built with Tauri and Rust. Solve [Lichess puzzles](https://database.lichess.org/#puzzles), then check them with Stockfish or see what a [Maia-3](https://github.com/CSSLab/maia3) player at your rating would do.

![Solving a puzzle](docs/screenshot.png)

- Filter by rating and theme
- Multi-move puzzles with hints and solutions
- Reads the compressed `.csv.zst` download and packs it for fast loading

## install

Download from the [latest release](https://github.com/outusuke/maia-puzzles/releases/latest):

- [Windows installer](https://github.com/outusuke/maia-puzzles/releases/latest/download/maia-puzzles-setup.exe)
- [Linux AppImage](https://github.com/outusuke/maia-puzzles/releases/latest/download/maia-puzzles.AppImage) (glibc 2.39 or newer)
- Android (arm64): run the **Android** workflow and download its artifact

Then get `lichess_db_puzzle.csv.zst` from Lichess and pick it with **Choose file**. The first load converts it and takes a few minutes.

## develop

Needs Rust, `cargo install tauri-cli`, Python 3, `git`, `g++` and a logged-in `gh`.

```sh
python3 scripts/fetch_assets.py
cargo tauri dev
```

Test:

```sh
cargo test --manifest-path src-tauri/Cargo.toml
```

More in [docs/development.md](docs/development.md).

## license

[GPL-3.0](LICENSE).

Built from [maia3-tauri](https://github.com/outusuke/maia3-tauri). Human insights from [maia-platform-frontend](https://github.com/CSSLab/maia-platform-frontend) (GPL-3.0). Models by [CSSLab](https://github.com/CSSLab/maia3). Puzzle features inspired by [offline-chess-puzzles](https://github.com/brianch/offline-chess-puzzles) by brianch (MIT). Puzzle data from Lichess (CC0). Analysis by [Stockfish](https://stockfishchess.org) (GPL-3.0), built on Linux from [dart-multistockfish](https://github.com/lichess-org/dart-multistockfish). Maia runs on [ONNX Runtime](https://onnxruntime.ai) (MIT). App framework: [Tauri](https://tauri.app) (MIT or Apache-2.0). Chess pieces by [Colin M. L. Burnett](https://commons.wikimedia.org/wiki/User:Cburnett) ([CC BY-SA 3.0](https://creativecommons.org/licenses/by-sa/3.0/)).
