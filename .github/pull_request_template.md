## What does this change?

<!-- A short description, and the issue it closes if there is one (e.g. "Closes #12"). -->

## How was it tested?

<!-- Tests you added, and anything you checked by hand (devices, MQTT clients, browsers). -->

## Checklist

- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass
- [ ] `npm run types:check`, `npm run check` and `npm run build` pass (if the frontend changed)
- [ ] New routes check that the user may see or change what they ask for
- [ ] `docs/` and the `Unreleased` section of CHANGELOG.md are updated (if users or devices see the change)
- [ ] No secrets, tokens, keys or certificates are committed
