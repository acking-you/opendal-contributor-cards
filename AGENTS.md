# AGENTS.md

Notes for coding agents working in this repository. `README.md` says what the project is, how to build it and how it is published; read it first.

## Layout

- `crates/`: the workspace; the crate table is in `README.md`. Logic with no I/O lives in `cards-model`, `cards-geom`, `cards-scene`, `cards-paint` and `cards-ledger`. Network and disk work is in `cards-github`, `cards-git`, `cards-avatars`, `cards-store`, `cards-site` and `cards-cli`. The browser is `cards-web` over `cards-gl`.
- `xtask/`: `cargo xtask web | dist | serve`.
- `docs/demo.gif`: the README's demo.
- Generated and never committed: `.cache/` (the OpenDAL clone, fetched history and activity, pictures, previews), `target/`, `dist/`.

## Commands

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p cards-web --target wasm32-unknown-unknown -- -D warnings
cargo test --workspace
cargo xtask dist      # the WebAssembly and the site, into dist/
cargo xtask serve     # the same, then serves http://localhost:8811/
```

`cards fetch` needs network access and a GitHub token; the cached data in `.cache/` is enough for everything else.

## Before you hand work back

1. Run fmt, both clippy runs (zero warnings) and the tests.
2. Run `cargo xtask dist` and open the site in a browser with a working GPU. GLSL is compiled only at runtime: a shader error appears only in the console, and the page falls back to its plain HTML list. Check that the console is clean, then try what you changed: the galaxy, a card (`/c/xuanwo/`), unfolding, the share sheet, the layouts.
3. For scripted checks, `window.cards.cardsState()` returns the director's state as JSON (mode, layout, focus, camera).

## Conventions

- Rust follows <https://github.com/acking-you/liftgate/blob/main/docs/2026-11-09-RUST.md>.
- Libraries return `thiserror` errors; only `cards-cli` uses `anyhow`.
- Behaviour belongs in `cards-scene`. `Director` knows nothing of the browser and is tested natively, so new behaviour comes with a test there.
- In `cards-web`, event listeners only push an `Ev` onto the queue and the frame loop drains it, so no handler re-enters `App`. The exceptions are what the browser allows only inside the user's gesture (the clipboard, `navigator.share`) and the share card's tilt, which only sets CSS variables.
- Interactive markup: `data-act` is handled in `App::act`, including prefixed acts such as `place-…`, `release-…` and `lit-…`; `data-layout` switches layouts; `data-tip` gives a hover tip. Escape every interpolated value with `esc()`; `cards-site` and `cards-web` each have one.
- Bump `cards_model::FORMAT` whenever a type in `cards-model` changes: the data is decoded strictly, and an old `world.bin` must be refused.
- The browser textures and the preview images share `cards-paint`. Previews are cached in `.cache/previews` by what they show; bump `cards_raster::RENDER_VERSION` when the painting changes.
- Project facts (releases, areas, titles, page copy, `exclude`) live in `cards-project`.
- Respect reduced motion: `Director::reduced_motion` and the `prefers-reduced-motion` block in `crates/site/assets/app.css`.
- Comments are plain prose that say why, in the voice of the existing code.

## Publishing

GitHub Pages serves the `gh-pages` branch, which holds only the built site. `README.md` has the commands. Publishing replaces that branch, so check with the owner before you push it.
