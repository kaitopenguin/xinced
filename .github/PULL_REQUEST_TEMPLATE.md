## Summary

<!-- Describe what this PR changes, why it is needed, and link any related issue (`Fixes #...`). -->

## Verification Checklist

- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes with **0 warnings / 0 errors** (`unwrap_used`/`expect_used`/`panic` denied).
- [ ] `cargo test --workspace` passes completely.
- [ ] Tested on PC Simulator (Windows or Linux Desktop) and/or real TrimUI Brick Pro hardware (`1024×768` viewport, no clipped or off-center text).
- [ ] Confirmed no personal prompt or scratch files (such as `MASTER_PROMPT.md`), temporary logs, or compiled binaries are included in the diff.

## Screenshots / Test Notes (if UI or Audio behavior changed)

<!-- Attach screenshots or specify DAC/firmware tested (StockOS / CrossMix / NextUI / SpruceOS). -->
