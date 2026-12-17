# The branch `jungle`

What JungleCord Desktop Native builds its window with: gpui-ce 0.3.0 as published on
crates.io, and the owner's changes on top of it.

- The first commit is the 21 crates of gpui-ce 0.3.0 from their `.crate` files (sha256 in
  `published.tsv`). They were published from 58ff797 and 41a42eb, which are not on GitHub;
  `gpui_mobile` and `gpui_ios` are on no public commit at all. The nearest public commit is
  dc9e55b306 (branch `docs-website`), 235 of 490 files the same.
- Every file is the published one but `.cargo_vcs_info.json` and each crate's `Cargo.lock`.
  Each `Cargo.toml` is the published, normalized one plus a `path` to the gpui-ce crates it
  names, so a git checkout builds them from each other; `Cargo.toml.orig` is upstream's.
- Every later commit is one change the published crates have no way to make, and says why
  in its message. Versions stay 0.3.0, or the app's `=0.3.0` stops using this branch.
- Never rewritten: the app pins a commit of this branch by `rev`.
