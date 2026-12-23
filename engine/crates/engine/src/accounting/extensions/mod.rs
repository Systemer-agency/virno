//! The extensions of the core: what one area of the core adds to a card that another area declares,
//! one file per target, as in a module (`src/extensions/`; `cargo xtask check-deps layout` keeps
//! the `impl Extension for` of the core here too). The core registers them from the areas they
//! belong to, so every registry keeps its order.

pub mod organization;
