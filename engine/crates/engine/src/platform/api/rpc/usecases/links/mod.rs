//! `links.*` — «Пов'язані документи» (структура підпорядкованості): `links.get` and
//! `links.group.list` over the core's tree (`platform::links::graph`). It is a separate namespace,
//! named after the core capability (`engine::links`) rather than part of `doc.*`: an assistant
//! loads one namespace at a time, and this keeps `doc` within its FULL budget. `LinkKind` and the
//! node schemas live here.

mod get;
mod group_list;
mod node;

pub use get::{LinksGet, LinksGetInput};
pub use group_list::{LinksExpandInput, LinksGroupList};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(LinksGet).usecase(LinksGroupList);
}
