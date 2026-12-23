//! Pure calculations of the module, without `ctx`, with unit tests next to them: the norm of a
//! trip by the formulas of the МР ([`norms`]), the table of the correction coefficients
//! ([`coefficients`]) and the consumption of a trip against its norm ([`consumption`]).

pub mod coefficients;
pub mod consumption;
pub mod norms;
