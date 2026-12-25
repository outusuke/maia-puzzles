# development

## assets

`scripts/fetch_assets.py` fills `src-tauri/resources/{models,ort,stockfish}/` (all gitignored). `MODELS` lists the Maia models to bundle.

Linux builds a lite Stockfish from [dart-multistockfish](https://github.com/lichess-org/dart-multistockfish). Windows uses the official release. `STOCKFISH_PATH` overrides the bundled engine.

## build

Run the **Models** workflow once, then **Windows** or **AppImage**.

## release

Run the **Release** workflow with the new version number.
