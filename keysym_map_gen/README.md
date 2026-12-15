# keysym-map-gen

A generator for the `KEYSYM_TO_NAME` and `NAME_TO_KEYSYM` lookup tables, based on the keysym generator for the `xkeysym` crate.

It reads the keysyms from libxkbcommon's `xkbcommon-keysyms.h` and also writes the keysym bounds derived from them:

```sh
cargo run -p keysym-generator -- /usr/include/xkbcommon/xkbcommon-keysyms.h src/keysyms_generated_phf.rs
```
