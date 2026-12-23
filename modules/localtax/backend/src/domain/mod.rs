//! Pure tax calculations of the module, without `ctx`: the values from the database (parameters,
//! catalog cards, earlier documents) are passed in as arguments, and `queries` and the documents
//! read them. Unit tests lie next to the code.

pub mod codes;
pub mod eco;
pub mod land;
pub mod property;
pub mod quarterly;
pub mod transport;
pub mod units;
pub mod water;
pub mod water_code;
