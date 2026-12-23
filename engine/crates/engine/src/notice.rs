//! `engine::notice`: the framework of the notice catalogue (platform, [`crate::platform::notice`])
//! and the accounting core's catalogue ([`EngineNotice`]).

pub use crate::accounting::invariants::notices::EngineNotice;
pub use crate::accounting::invariants::notices::policy::EnginePolicyNotice;
pub use crate::accounting::invariants::notices::records::EngineRecordNotice;
pub use crate::accounting::invariants::notices::settlements::EngineSettlementNotice;
pub use crate::accounting::invariants::notices::vat::EngineVatNotice;
pub use crate::platform::notice::*;
pub use crate::platform::notices::PlatformNotice;
