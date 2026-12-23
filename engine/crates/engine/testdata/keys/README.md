# Test signing key

`test-2026.key` is the private ed25519 key that signs the test data pack of the tests. It is
public on purpose and is not a secret.

Only a test build trusts it: `TrustedKeys::of_build` adds it under `cfg(test)` or the feature
`test-stubs`, which only `[dev-dependencies]` enable (`src/platform/reference/keys.rs`). A release
build trusts the official public keys alone, so a pack signed with this key is refused there.

---

`test-2026.key` — приватний ключ ed25519, яким підписано тестовий пакет даних. Він публічний
навмисно і не є секретом. Йому довіряє лише тестова збірка (`cfg(test)` або функція `test-stubs`,
яку вмикають лише `[dev-dependencies]`); релізна збірка відмовляє пакету з цим підписом.
