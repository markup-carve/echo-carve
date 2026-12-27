# Echo Carve

[![CI](https://img.shields.io/github/actions/workflow/status/markup-carve/echo-carve/ci.yml?branch=main&label=CI)](https://github.com/markup-carve/echo-carve/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

Echo Carve renders [Carve 0.2](https://markup-carve.github.io/carve/) documents as HTML in [Echo](https://echoc.dev/) programs.

## Install

Requires Echo 0.16 or newer, Rust and Cargo, and `clang` for linking. The native bridge uses a pinned Git revision of `carve-lang`.

```sh
CARGO_TARGET_DIR=native/target cargo build --release --locked --manifest-path native/Cargo.toml
```

## Usage

The [render example](https://github.com/markup-carve/echo-carve/blob/main/examples/render.eco) uses the `carve::to_html` API:

```echo
echo carve::to_html("# Hello\n\n/italic/ and *bold*.");
```

Source archives leave out `docs` and `examples`. In a checkout of the repository, build it from the `examples` directory and run it with the native library on the search path:

```sh
cd examples
echoc build --release --target render -o render
LD_LIBRARY_PATH=../native/target/release ./render # Linux
# DYLD_LIBRARY_PATH=../native/target/release ./render # macOS
```

For errors, use `carve::try_to_html`. The default renderer escapes raw HTML and denies unsafe URL schemes. It replaces malformed UTF-8 source bytes with replacement characters. Render options are not exposed by this binding.

These functions leave includes such as `{{ chapter.crv }}` as written. To expand them, pass the source and the path of its file to `carve::try_to_html_with_includes`, as [`examples/cli.eco`](https://github.com/markup-carve/echo-carve/blob/main/examples/cli.eco) does. Only files inside the directory of that path are read.

## Documentation

- [Carve documentation](https://markup-carve.github.io/carve/)
- [Design and API](https://github.com/markup-carve/echo-carve/blob/main/docs/design.md)
- [Testing](https://github.com/markup-carve/echo-carve/blob/main/docs/testing.md)
- [Performance](https://github.com/markup-carve/echo-carve/blob/main/docs/performance.md)
