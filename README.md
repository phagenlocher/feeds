# feeds

**feeds** is a lightweight desktop RSS/Atom/JSON Feed **indexer**, written in
Rust with a native [GPUI](https://gpui.rs/) interface using [GPUI Kit](https://gpui-kit.com).

It fetches feed metadata, catalogs entries, and tracks read/unread state, and does nothing else.

> **Note:** This software is still under heavy development, and backwards
> compatibility may be broken at any time.

## Feed Discovery

When adding a feed it's often enough to just paste the domain of a blog or
publication without finding the specific RSS/Atom URL.
You want to add `https://lobste.rs/` feeds but don't know where the correct URL
is? No problem.
Or do you only want to add the feed of a tag like `https://lobste.rs/t/compilers`?
Just paste it.
**feeds** tries to discover RSS/Atom/JSON Feed URLs from arbitrary URLs and
checks that they return parseable feeds before offering them to add.

There is also special logic for adding feeds from:

* YouTube
* Medium
* Reddit
* Substack

## Why an indexer?

An _indexer_ is different from a _reader_ in that it only shows you the entries
of a feed but doesn't display them. The displaying is left to the system's
browser. Since many blogs feature their own design and often some
JavaScript-powered features, it only makes sense to delegate the display of
posts to browsers and not handle that internally. This program is only about
keeping track of what feed entries you have seen or not.

## Data

* Database: `~/.feeds/feeds.db` (SQLite) — holds everything that is
  persistent, including the settings (font size, update interval, fetch
  timeout, appearance, desktop notifications, tag colors)
* Override the directory with `--data-dir` / `-d`.
* Other flags: `--verbose` / `-v` (debug logging) and `--version`.

## Development

Architecture, requirements, build and run instructions, packaging and checks
are documented in [`DEVELOPMENT.md`](DEVELOPMENT.md).
