# Contributing

## Rules for this repository

1. **English only.** Code, comments, interface text, documentation and commit messages.
2. **One job per file.** Put new code in the module or folder that owns the subject. See the [developer guide](docs/development.md).
3. **No working material.** Do not commit mock-ups, task notes, old versions, build output or local data. Git history keeps old versions.
4. **Firmware is source code.** Put device code in real `.c` or `.cpp` files under `templates/`, not in strings.
5. **Never guess about hardware.** Addresses, pins and chip limits come from the vendor's documentation. Leave a value empty when you are not sure.
6. **Protect the board.** An action that erases or overwrites a chip asks the user first.
7. **Test what you change.** Format, lint and tests must pass.

## Commit messages

Write one short line in the imperative, for example `Add the ESP32-C61 to the chip catalog`.
