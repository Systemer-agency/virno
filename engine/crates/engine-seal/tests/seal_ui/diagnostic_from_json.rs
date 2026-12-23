//! A module does not read a closing diagnostic from JSON, because that would make one with any
//! code. `Diagnostic` has no `Deserialize`: the core reads back the diagnostics it saved itself
//! (`kept_diagnostics`, a mirror for serde).
fn from_json<'de, D: engine::usecase::receipt_serde::Deserializer<'de>>(d: D) {
    let _ = <engine::closing::Diagnostic as engine::usecase::receipt_serde::Deserialize>::deserialize(d);
}

fn main() {
    let _ = from_json::<'static, engine::usecase::receipt_serde::de::value::UnitDeserializer<engine::usecase::receipt_serde::de::value::Error>>;
}
