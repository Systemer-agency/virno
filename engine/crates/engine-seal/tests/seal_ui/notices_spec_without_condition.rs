//! `NoticeSpec` has no default, so a spec
//! without its condition does not compile.
use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

engine::notices! {
    pub enum DemoNotice {
        CodeMissing = "demo.code_missing" => NoticeSpec {
            label: "Не заповнено код",
            kind: NoticeKind::Warning,
            norm: NoticeNorm::Program { reason: "Код потрібен у звітах" },
            fix: Fix::Informational,
        },
    }
}

fn main() {}
