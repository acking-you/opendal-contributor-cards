# OpenDAL Contributor Cards

A card for everyone who has contributed to [Apache OpenDAL](https://github.com/apache/opendal), laid out as a 3D world you can fly through. All of it is Rust: the site builder runs on your machine, and the world in the browser is Rust compiled to WebAssembly, drawing with WebGL2.

**Live site: <https://acking-you.github.io/opendal-contributor-cards/>**

<p align="center">
  <img src="docs/demo.gif" alt="The galaxy of contributor cards: the mouse lens, opening a card, its parts, turning it over, unfolding its land, the share card, the five layouts and the big bang">
</p>

Every card is cut from its owner's work. Its number is the order they first showed up in. The front is a landscape whose summits are the services and bindings they changed, and the back has a bar for every release they are in. The changes come from the commit history, and the reviews, issues and discussions from GitHub's API.

## What you can do

Everything on the screen answers the mouse, and nearly everything can be clicked.

**In the world**

- The galaxy keeps turning. Cards near the mouse swell and come forward, sparks follow the pointer and the dust swirls round it. Leave it alone for a few seconds and the camera starts to orbit.
- Hover a card to see who it is, and click it to fly in.
- Click empty space to send a shockwave through the crowd. Click the sky beyond the disk to launch a shooting star.
- Drag to orbit; scroll or pinch to zoom.
- The dock switches between five layouts: Galaxy, Helix (by when people arrived), Globe, Titles (grouped by title) and Wall (in number order). Its last button lists everyone as plain HTML instead. The years and titles floating in the layouts are buttons that light up everyone they name.
- In the intro, each phrase does what it says. "Reviewed a pull request" lights up every reviewer, "numbered in the order they first showed up" switches to the Wall, and "a landscape whose summits…" opens a card and raises its land. The totals are buttons, and clicking the title replays the big bang.
- The hints along the bottom are buttons too: "Click a card" opens a random one, and "Click the void" sends a shockwave.
- Search by name, handle, place (`s3`, `python`) or title (`Reviewer`); everyone else dims.

**On a card**

- The card tilts towards the mouse and its foil catches the light.
- Every part of both faces has a tip and does something. The number copies the card's link; the title and the "since" date light up everyone who shares them; the release count turns the card over; the commit count lists every change; a summit raises the land and lists what changed there; the picture, name and handle open the GitHub profile.
- Click or drag the card to turn it over. On the back, a release bar lists what they shipped in it, and each of the latest changes opens its pull request.
- Scroll in to unfold the land into 3D terrain. The sun follows the mouse, and the summit labels narrow the list to that place.
- In the side panel, the figures, places and contribution wall are buttons: they filter the list by kind of work, place or month.

**Sharing**

- Every card has its own page, such as `/c/xuanwo/`, with a title, a description and a preview image, so a pasted link unfurls into the card.
- Share opens a holographic copy of the card that follows the mouse and turns over when pressed. From there you can copy the link, post on X, download a PNG or use the system share sheet.

**Keyboard**

| Key | What it does |
| --- | --- |
| `/` or `Ctrl`/`Cmd` + `K` | Search |
| `Esc` | Step back: fold the land, close the card, clear what is lit |
| `→` / `j`, `←` / `k` | Next or previous card; with no card open, orbit |
| `↑` `↓` | Tilt the view |
| `f` or `Space` | Turn the card over |
| `u` | Unfold or fold the land |
| `1` – `5` | Switch layout |
| `+` `−` | Zoom |

With `prefers-reduced-motion` set, cards move straight to their places and the camera drift, shockwaves and shooting stars are off. Without WebGL2, every page still works as plain HTML, with everyone listed.

## Tech stack

- **Rust 2024 edition** on the stable toolchain: one Cargo workspace of 16 crates plus an `xtask`.
- **In the browser:** Rust compiled to `wasm32-unknown-unknown` and bound to the page with `wasm-bindgen`, `web-sys`, `js-sys` and `wasm-bindgen-futures`. There is no JavaScript framework and no npm; the only JavaScript is the loader `wasm-bindgen` generates and the one line that starts it. The release profile uses LTO, one codegen unit and `panic = "abort"`, and Binaryen's `wasm-opt -O3` runs over the result, for a module of about 500 KB.
- **Rendering:** a hand-written WebGL2 renderer. `cards-gl` is a thin, safe layer (programs with cached uniforms, buffers, textures, render targets), and the GLSL ES 3.00 shaders live in `cards-web`. The whole crowd is one instanced draw. Each frame goes into a multisampled HDR target, then through a six-level bloom, ACES tone mapping and a little film grain. `glam` does the maths and `bytemuck` packs the GPU buffers.
- **Cards:** `cards-paint` lays out a card's type, picture, summits and release stripe once, for any 2D surface: a Canvas 2D texture in the browser, or `tiny-skia` with `fontdue` for the preview images, using bundled Inter and JetBrains Mono. Each card's terrain and outline come from `cards-geom`, seeded per person, so a card looks the same everywhere.
- **Data:** `serde` with `postcard`. Every card fits in one binary file of about 190 KB; a card's full record is fetched when it is opened.
- **The build:** `ureq` for GitHub's GraphQL API, the `git` command line for tags and the commit graph, `regex` for conventional-commit subjects, `unicode-normalization` for matching authors' names, `image` for the pictures and their atlas, `sha1_smol` for content hashes, `clap` for the command line, `thiserror` in the libraries and `anyhow` in the binary.
- **Hosting:** static files only. Links are relative and assets are named by a hash of their contents, so the site works under any path, GitHub Pages included.

## Crates

| Crate | What it does |
| --- | --- |
| `cards-model` | The data the builder and the browser share: every card, the releases, the project's labels. |
| `cards-geom` | The geometry a card is cut from: its seeded terrain, summits and rounded outline. |
| `cards-source` | What the cards are built from, as fetched: the commit history, the activity, facts read from a clone. |
| `cards-store` | The build's state files: JSON caches, read tolerantly and replaced atomically. |
| `cards-project` | What the cards know about OpenDAL: releases, areas, titles, copy, and who is left out. |
| `cards-git` | Reads tags, the commit graph and full subjects from a clone. |
| `cards-github` | Fetches the commit history and activity from GitHub's GraphQL API, incrementally. |
| `cards-ledger` | Turns all of that into everyone's card: who, in what order, what they did, in which releases. |
| `cards-avatars` | Downloads profile pictures once and packs them into one atlas. |
| `cards-paint` | Lays out and paints a card's ink onto any 2D surface. |
| `cards-raster` | Paints cards without a browser, for the link previews. |
| `cards-scene` | The world's behaviour: layouts, the camera, card physics, picking, focus and unfold. Pure and tested off the browser. |
| `cards-gl` | A thin, safe layer over WebGL2. |
| `cards-web` | The browser half: the world in WebGL2, compiled to WebAssembly. |
| `cards-site` | Writes the static site: the world page, a page per card, the data and the assets. |
| `cards-cli` | The `cards` command: `fetch`, `stats`, `build`, `serve`. |
| `xtask` | `cargo xtask web`, `cargo xtask dist`, `cargo xtask serve`. |

## Build it yourself

You need:

- Rust stable. `rust-toolchain.toml` adds the `wasm32-unknown-unknown` target, clippy and rustfmt.
- The `wasm-bindgen` CLI at the crate's version: `cargo install wasm-bindgen-cli --version 0.2.130`.
- Optionally, `wasm-opt` from Binaryen (`brew install binaryen`) for a smaller module. The build skips it when it is missing.
- `git`, and a GitHub token for fetching: `$GITHUB_TOKEN`, or a signed-in GitHub CLI (`gh auth login`).

```sh
# a clone of OpenDAL, without file contents
git clone --filter=blob:none --no-checkout https://github.com/apache/opendal .cache/repo

# the commit history and activity, into .cache/ (later runs fetch only what is new)
cargo run --release -p cards-cli -- fetch

# the WebAssembly and the site, into dist/, then served at http://localhost:8811/
cargo xtask serve
```

`cargo xtask dist` builds `dist/` without serving it. `cargo run --release -p cards-cli -- stats` prints who the ledger finds without building anything. Run `cargo run -p cards-cli -- --help` for every option.

| Setting | Effect |
| --- | --- |
| `CARDS_BASE_URL` | The site's public address, used in link previews. Defaults to `https://acking-you.github.io/opendal-contributor-cards/`. |
| `CARDS_MODE=official` | Drops the "unofficial" label and disclaimer, for a page the OpenDAL project publishes itself. |
| `GITHUB_TOKEN` | The token `cards fetch` uses; without it, the GitHub CLI's token is used. |

To leave someone out, add their card id or GitHub login to `exclude` in `crates/project/src/lib.rs` and rebuild.

## Publishing to GitHub Pages

Pages serves the root of the `gh-pages` branch, which holds only the built site. Each publish replaces the branch:

```sh
cargo xtask dist
site=$(mktemp -d) && cp -R dist/. "$site" && cd "$site" \
  && git init -q -b gh-pages && git add -A && git commit -qm "Publish the site" \
  && git push --force git@github.com:acking-you/opendal-contributor-cards.git gh-pages
```

## License

Apache License 2.0; see [LICENSE](LICENSE). The bundled Inter and JetBrains Mono fonts are under the SIL Open Font License (`crates/raster/fonts/`).

Apache OpenDAL, OpenDAL and Apache are trademarks of The Apache Software Foundation. This is an unofficial community project, not affiliated with or endorsed by the ASF or the OpenDAL project. Contributor names and pictures come from public GitHub data; to have a card removed, open an issue.
