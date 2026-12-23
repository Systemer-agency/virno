//! A notice code is declared with its spec (the condition, the norm, the action, the cases); a code
//! alone does not compile.
engine::notices! {
    pub enum DemoNotice {
        CodeMissing = "demo.code_missing",
    }
}

fn main() {}
