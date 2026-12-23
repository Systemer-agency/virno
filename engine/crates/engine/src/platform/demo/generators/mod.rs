//! Generators of the volume layer: fictional people, companies, requisites with valid check digits,
//! addresses, and the calendar factors of the flows. Every generator is a pure function of its
//! arguments, either a counter the session keeps (the `n`-th person, the `n`-th company) or a
//! [`super::DemoRng`] stream. So a database is the same on every run, and `demo.extend` continues
//! it without a list of what is already taken.
//!
//! Uniqueness: the `n`-th name of a kind is the `n`-th element of a fixed permutation of the name
//! space ([`super::rng::nth_of_permutation`]), never a draw with replacement. A template keeps
//! **one counter per kind for the whole database** (all people, including staff, ФОП and contacts,
//! share the person counter; all legal entities share the company counter), so names, ЄДРПОУ,
//! РНОКПП, IBAN and e-mails never repeat.

pub mod addresses;
pub mod calendar;
pub mod companies;
pub mod people;
pub mod requisites;
