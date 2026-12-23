//! `costs.mapping.*`: «Відповідність витрат класу 8», the rows of the table with their dates (an
//! information register, like the analytics rules), read and changed from a date
//! (`crate::accounting::costs::mapping`).

mod mapping_list;
mod mapping_set;

pub use mapping_list::{MappingList, MappingListInput, MappingListOutput};
pub use mapping_set::{MappingSet, MappingSetInput};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(MappingList).usecase(MappingSet);
}
