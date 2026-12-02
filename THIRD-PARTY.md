# Third-party code

KLight is GPL-3.0-or-later (`LICENSE`). The Rust dependencies and their
licenses are listed by `cargo deny list`. The code below is not a Rust crate,
so that list and `deny.toml` do not see it.

| Code | Where | License |
|---|---|---|
| [Ableton Link](https://github.com/ableton/link) | git submodule `crates/klight-link/vendor/link` | GPL-2.0-or-later (used under GPL-3.0), or a commercial license from Ableton |
| [Asio standalone](https://github.com/chriskohlhoff/asio) | submodule of Link, `modules/asio-standalone` | Boost Software License 1.0 |

Both are compiled into `klight-engine` when the cargo feature `link` is on (the
default). Their license texts are in the submodules (`LICENSE.md`,
`GNU-GPL-v2.0.md`; Asio's `COPYING`). A distribution of the sources must
include the submodules.

## npm

The UI depends on [three.js](https://threejs.org) (MIT) for the 3D stage view;
it is loaded only when that view is opened. MIT is compatible with
GPL-3.0-or-later.

Ableton and Link are trademarks of Ableton AG.
