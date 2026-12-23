//! JSON Schema (draft-07) of a stored trace, that is, of the JSON of [`Trace::to_json`], for the
//! OpenRPC document of the API and for anyone who reads stored explanations.
//!
//! Every type is a named schema: `Trace`, `TraceNode`, `TraceValue`, `TraceUnit`, `TraceRounding`,
//! `TraceSource`, `TraceDocRef`, `TraceReason`, `TraceTable` (and the `Id` of the kernel they refer
//! to). They come from the `schemars::JsonSchema` implementations below, so a structure that holds
//! a [`Trace`] or a [`Value`] derives its own schema as usual; [`components`] gives them as a map
//! for a document that keeps shared schemas elsewhere, and [`document`] as one standalone schema.
//!
//! The schema of the explanation the API returns is built over these: to a node, an operand, a
//! reason and a table it adds what the registry of rules knows (names, norms), and to the trace the
//! document, the title and the text.

use std::borrow::Cow;

use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde_json::{Map, Value as Json};

use super::{DocRef, Node, Op, Reason, Rounding, Source, Trace, TraceTable, Unit, Value};
use crate::Id;

/// The named schemas of a trace, keyed by name, with the references between them written for
/// a document that keeps them under `definitions_path`: `"/components/schemas"` for the OpenRPC
/// document, `"/definitions"` for a draft-07 schema.
pub fn components(definitions_path: &str) -> Map<String, Json> {
    let mut generator = SchemaSettings::draft07()
        .with(|s| s.definitions_path = definitions_path.to_owned().into())
        .for_serialize()
        .into_generator();
    generator.subschema_for::<Trace>();
    generator.take_definitions(true)
}

/// A standalone draft-07 schema of a stored trace: the root refers to `#/definitions/Trace`.
pub fn document() -> Json {
    serde_json::json!({
        "$schema": "http://json-schema.org/draft-07/schema#",
        "$ref": "#/definitions/Trace",
        "definitions": components("/definitions"),
    })
}

macro_rules! named_schema {
    ($type:ty, $name:literal, |$generator:ident| $schema:expr) => {
        impl JsonSchema for $type {
            fn schema_name() -> Cow<'static, str> {
                $name.into()
            }

            fn schema_id() -> Cow<'static, str> {
                concat!("kernel::trace::", $name).into()
            }

            fn json_schema($generator: &mut SchemaGenerator) -> Schema {
                $schema
            }
        }
    };
}

named_schema!(Unit, "TraceUnit", |_generator| json_schema!({
    "type": "string",
    "title": "Одиниця значення",
    "description": "MONEY — сума з двома знаками; MONEY_EXACT — сума без округлення до копійки; RATE — частка (0.18 — це 18 %); PERCENT — відсотки; QTY — кількість; DAYS, HOURS, MONTHS — дні, години, місяці; COUNT — число об'єктів; COEF — число без одиниці; DATE — дата; PERIOD — місяць; TEXT — текст (лише в таблицях і параметрах причин); FX_RATE — курс: гривень за одиницю валюти currency",
    "enum": Unit::ALL.map(Unit::code),
}));

named_schema!(Rounding, "TraceRounding", |_generator| json_schema!({
    "type": "string",
    "title": "Правило округлення",
    "description": "HALF_UP — половина від нуля, правило всієї системи; HALF_EVEN — половина до парної; UP — від нуля; DOWN — до нуля; CEIL — до більшого; FLOOR — до меншого",
    "enum": Rounding::ALL.map(Rounding::code),
}));

named_schema!(Value, "TraceValue", |generator| json_schema!({
    "type": "object",
    "title": "Значення з одиницею",
    "required": ["unit", "value"],
    "properties": {
        "unit": generator.subschema_for::<Unit>(),
        "value": {
            "type": "string",
            "description": "Канонічний запис: число з крапкою й усіма знаками («510.4800»), дата «РРРР-ММ-ДД», місяць «РРРР-ММ», текст",
        },
        "currency": {
            "type": "string",
            "pattern": "^[A-Z]{3}$",
            "description": "Іноземна валюта суми чи курсу (FX_RATE — завжди); без неї сума в гривнях",
        },
    },
    "additionalProperties": false,
    "examples": [{"unit": "MONEY", "value": "100.00", "currency": "USD"}],
}));

/// The properties of a reference to a document, shared by `TraceDocRef` and the `DOCUMENT`
/// source.
fn doc_ref_properties(generator: &mut SchemaGenerator) -> Map<String, Json> {
    let mut properties = Map::new();
    properties.insert("id".into(), generator.subschema_for::<Id>().to_value());
    properties.insert("type".into(), serde_json::json!({"type": "string"}));
    properties.insert("number".into(), serde_json::json!({"type": "string"}));
    properties.insert(
        "date".into(),
        serde_json::json!({"type": "string", "format": "date"}),
    );
    properties.insert(
        "version".into(),
        serde_json::json!({"type": "integer", "description": "Версія, яку прочитав розрахунок"}),
    );
    properties
}

named_schema!(DocRef, "TraceDocRef", |generator| json_schema!({
    "type": "object",
    "title": "Документ-джерело",
    "description": "Документ, з якого взято значення: тип, номер і дата на момент розрахунку",
    "required": ["id", "type", "number", "date"],
    "properties": doc_ref_properties(generator),
    "additionalProperties": false,
}));

/// The schema of one source `kind`: exactly the fields of that kind.
fn source_kind(kind: &str, title: &str, required: &[&str], properties: Json) -> Json {
    let mut all = Map::new();
    all.insert("kind".into(), serde_json::json!({"const": kind}));
    if let Json::Object(properties) = properties {
        all.extend(properties);
    }
    let mut required_all = vec!["kind"];
    required_all.extend(required);
    serde_json::json!({
        "title": title,
        "required": required_all,
        "properties": all,
        "additionalProperties": false,
    })
}

named_schema!(Source, "TraceSource", |generator| {
    let string = || serde_json::json!({"type": "string"});
    let date = || serde_json::json!({"type": "string", "format": "date"});
    let filter =
        || serde_json::json!({"type": "object", "additionalProperties": {"type": "string"}});
    let id = generator.subschema_for::<Id>().to_value();
    let mut document = doc_ref_properties(generator);
    document.insert("path".into(), string());
    json_schema!({
        "type": "object",
        "title": "Джерело операнда",
        "description": "Звідки взято значення операнда; вид джерела — kind. validFrom — початок дії версії норми чи запису політики, path — шлях поля як у fieldStates, filter — умови відбору рядків чи записів, through — дата, по яку взято записи регістру",
        "oneOf": [
            source_kind("NORM", "Норма законодавства", &["code", "validFrom"], serde_json::json!({
                "code": string(),
                "validFrom": date(),
                "legalRef": {
                    "description": "Підстава версії: текст або поля act, actDate, article, redaction, note, verified",
                    "type": ["string", "object"],
                },
            })),
            source_kind("POLICY", "Опція облікової політики", &["section", "option"], serde_json::json!({
                "section": string(),
                "option": string(),
                "validFrom": date(),
            })),
            source_kind("FIELD", "Поле цього документа", &["path"], serde_json::json!({"path": string()})),
            source_kind("DOCUMENT", "Інший документ або його поле", &["id", "type", "number", "date"], Json::Object(document)),
            source_kind("CATALOG", "Елемент довідника або його поле", &["type", "id"], serde_json::json!({
                "type": string(),
                "id": id,
                "field": string(),
            })),
            source_kind("ROWS", "Рядки табличної частини цього документа", &["table", "count"], serde_json::json!({
                "table": string(),
                "filter": filter(),
                "count": {"type": "integer", "minimum": 0},
            })),
            source_kind("REGISTER", "Записи регістру", &["register"], serde_json::json!({
                "register": string(),
                "filter": filter(),
                "through": date(),
                "documents": {"type": "array", "items": generator.subschema_for::<DocRef>()},
            })),
            source_kind("TABLE", "Значення з таблиці цього сліду", &["table", "column"], serde_json::json!({
                "table": string(),
                "column": string(),
            })),
            source_kind("CALENDAR", "Виробничий календар", &["from", "to"], serde_json::json!({
                "from": date(),
                "to": date(),
            })),
            source_kind("SETTING", "Налаштування програми", &["code", "value"], serde_json::json!({
                "code": string(),
                "value": {"type": "string", "description": "60, true, BY_TERM"},
            })),
            source_kind("CONSTANT", "Число з тексту норми", &[], serde_json::json!({})),
            source_kind("INPUT", "Передано в розрахунок або введено користувачем", &[], serde_json::json!({})),
        ],
    })
});

named_schema!(Reason, "TraceReason", |generator| json_schema!({
    "type": "object",
    "title": "Причина розгалуження",
    "description": "Чому розрахунок пішов цією гілкою: код причини з правила (UPPER_SNAKE_CASE) і значення, за якими гілку обрано",
    "required": ["code", "params"],
    "properties": {
        "code": {"type": "string"},
        "params": {"type": "object", "additionalProperties": generator.subschema_for::<Value>()},
    },
    "additionalProperties": false,
}));

named_schema!(TraceTable, "TraceTable", |generator| json_schema!({
    "type": "object",
    "title": "Таблиця сліду",
    "description": "Таблиця, на яку спирається формула: місяці розрахункового періоду, індекси споживчих цін",
    "required": ["code", "columns", "rows"],
    "properties": {
        "code": {"type": "string"},
        "columns": {
            "type": "array",
            "items": {
                "type": "object",
                "required": ["key", "unit"],
                "properties": {"key": {"type": "string"}, "unit": generator.subschema_for::<Unit>()},
                "additionalProperties": false,
            },
        },
        "rows": {
            "type": "array",
            "description": "По клітинці на стовпець: канонічний запис значення одиниці стовпця або null",
            "items": {"type": "array", "items": {"type": ["string", "null"]}},
        },
        "totals": {
            "type": "object",
            "description": "Підсумки: ключ стовпця — канонічний запис",
            "additionalProperties": {"type": "string"},
        },
        "truncated": {"type": "boolean", "description": "Рядки обрізано, підсумки — за всіма рядками"},
    },
    "additionalProperties": false,
}));

named_schema!(Node, "TraceNode", |generator| {
    let value = generator.subschema_for::<Value>().to_value();
    let reason = serde_json::json!({"type": "string"});
    let node = generator.subschema_for::<Node>().to_value();
    json_schema!({
        "type": "object",
        "title": "Вузол формули",
        "description": "Операція, операнд, сума стовпця таблиці або результат вкладеного сліду. value — значення, яке дав розрахунок у вузлі; reason — код причини, через яку взято цю гілку (сама причина — у reasons сліду)",
        "oneOf": [
            {
                "title": "Операція",
                "required": ["op", "value", "args"],
                "properties": {
                    "op": {
                        "type": "string",
                        "description": "ADD, SUB, MUL, DIV — два аргументи; MIN, MAX — один і більше; SUM — скільки завгодно; NEG — зміна знака; ROUND — args[0] до scale знаків за правилом mode (без mode — HALF_UP); ALLOCATE — частка index суми args[0], розподіленої за вагами args[1..] з округленням до scale знаків, залишок — найбільшій вазі",
                        "enum": Op::CODES,
                    },
                    "scale": {"type": "integer", "minimum": 0, "maximum": 28},
                    "mode": generator.subschema_for::<Rounding>(),
                    "index": {"type": "integer", "minimum": 0},
                    "value": value,
                    "reason": reason,
                    "args": {"type": "array", "items": node},
                },
                "additionalProperties": false,
            },
            {
                "title": "Операнд",
                "required": ["operand", "value", "source"],
                "properties": {
                    "operand": {"type": "string", "description": "Код ролі в правилі: income, rate"},
                    "value": value,
                    "reason": reason,
                    "source": generator.subschema_for::<Source>(),
                },
                "additionalProperties": false,
            },
            {
                "title": "Сума стовпця таблиці сліду",
                "required": ["sumOf", "value"],
                "properties": {
                    "sumOf": {
                        "type": "object",
                        "required": ["table", "column"],
                        "properties": {"table": {"type": "string"}, "column": {"type": "string"}},
                        "additionalProperties": false,
                    },
                    "value": value,
                    "reason": reason,
                },
                "additionalProperties": false,
            },
            {
                "title": "Результат вкладеного сліду",
                "required": ["child", "value"],
                "properties": {
                    "child": {"type": "string", "description": "Ключ у children"},
                    "value": value,
                    "reason": reason,
                },
                "additionalProperties": false,
            },
        ],
    })
});

named_schema!(Trace, "Trace", |generator| {
    let nested = generator.subschema_for::<Trace>().to_value();
    json_schema!({
        "type": "object",
        "title": "Слід розрахунку",
        "description": "Збережений факт одного розрахунку: результат, дерево формули, причини розгалужень, таблиці й вкладені сліди. Назви, норми й пункти облікової політики додає реєстр правил під час читання",
        "required": ["rule", "result", "formula", "reasons", "tables", "children"],
        "properties": {
            "key": {"type": "string", "description": "Ключ вкладеного сліду; у сліді верхнього рівня поля немає"},
            "rule": {"type": "string", "description": "Код правила розрахунку: payroll.pdfo"},
            "result": generator.subschema_for::<Value>(),
            "formula": generator.subschema_for::<Node>(),
            "reasons": {"type": "array", "items": generator.subschema_for::<Reason>()},
            "tables": {"type": "array", "items": generator.subschema_for::<TraceTable>()},
            "children": {"type": "array", "items": {"allOf": [nested, {"required": ["key"]}]}},
        },
        "additionalProperties": false,
    })
});

#[cfg(test)]
pub(crate) mod tests {
    use proptest::prelude::*;
    use serde_json::json;

    use super::super::tests::{examples, props};
    use super::*;

    thread_local! {
        static VALIDATOR: jsonschema::Validator = jsonschema::options()
            .with_draft(jsonschema::Draft::Draft7)
            .build(&document())
            .unwrap_or_else(|e| panic!("the schema of a trace compiles: {e}"));
    }

    fn errors(instance: &Json) -> Vec<String> {
        VALIDATOR.with(|v| {
            v.iter_errors(instance)
                .take(5)
                .map(|e| format!("{e} at {}", e.instance_path()))
                .collect()
        })
    }

    /// Asserts that the JSON of a trace matches the schema (called for every trace the tests
    /// build).
    #[track_caller]
    pub(crate) fn assert_matches(trace: &Trace) {
        let json = serde_json::to_value(trace).unwrap();
        let errors = errors(&json);
        assert!(errors.is_empty(), "{}: {}", trace.rule(), errors.join("; "));
    }

    #[test]
    fn the_examples_of_the_design_match_the_schema() {
        let traces = examples::traces();
        assert_eq!(traces.len(), 11);
        for trace in &traces {
            assert_matches(trace);
        }
    }

    /// The schema lists exactly the codes the kernel writes.
    #[test]
    fn the_schema_names_every_code() {
        let schemas = components("/definitions");
        let mut names: Vec<&str> = schemas.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "Id",
                "Trace",
                "TraceDocRef",
                "TraceNode",
                "TraceReason",
                "TraceRounding",
                "TraceSource",
                "TraceTable",
                "TraceUnit",
                "TraceValue"
            ]
        );
        assert_eq!(
            schemas["TraceUnit"]["enum"],
            json!(Unit::ALL.map(Unit::code))
        );
        for unit in Unit::ALL {
            assert_eq!(serde_json::to_value(unit).unwrap(), json!(unit.code()));
        }
        assert_eq!(
            schemas["TraceRounding"]["enum"],
            json!(Rounding::ALL.map(Rounding::code))
        );
        for mode in Rounding::ALL {
            assert_eq!(serde_json::to_value(mode).unwrap(), json!(mode.code()));
        }
        assert_eq!(
            schemas["TraceNode"]["oneOf"][0]["properties"]["op"]["enum"],
            json!(Op::CODES)
        );
        let kinds: Vec<&Json> = schemas["TraceSource"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| &s["properties"]["kind"]["const"])
            .collect();
        assert_eq!(json!(kinds), json!(Source::KINDS));
    }

    /// The references follow the path the caller keeps shared schemas under.
    #[test]
    fn components_refer_to_each_other_by_the_given_path() {
        let schemas = components("/components/schemas");
        assert_eq!(
            schemas["Trace"]["properties"]["formula"],
            json!({"$ref": "#/components/schemas/TraceNode"})
        );
        assert_eq!(
            schemas["TraceNode"]["oneOf"][0]["properties"]["args"]["items"],
            json!({"$ref": "#/components/schemas/TraceNode"})
        );
        assert_eq!(
            schemas["Trace"]["properties"]["children"]["items"]["allOf"][0],
            json!({"$ref": "#/components/schemas/Trace"})
        );
        let text = serde_json::to_string(&schemas).unwrap();
        assert!(!text.contains("#/definitions/"));
        // The schemas are small enough for the API discovery levels (a method with its components
        // within 24 KB, a component it embeds within 12 KB): the API explanation is built over
        // these schemas.
        let sizes: Vec<(usize, &String)> = schemas
            .iter()
            .map(|(name, schema)| (schema.to_string().len(), name))
            .collect();
        assert!(sizes.iter().all(|(size, _)| *size <= 4 * 1024), "{sizes:?}");
        assert!(text.len() <= 12 * 1024, "{} bytes: {sizes:?}", text.len());

        let document = document();
        assert_eq!(document["$ref"], "#/definitions/Trace");
        assert!(document["definitions"]["TraceValue"].is_object());
        // A structure that holds a trace derives its schema as usual.
        #[derive(JsonSchema)]
        #[expect(
            dead_code,
            reason = "the fields are read only by the derive of the schema"
        )]
        struct Stored {
            trace: Trace,
            result: Value,
        }
        let stored = serde_json::to_value(
            SchemaSettings::draft07()
                .into_generator()
                .into_root_schema_for::<Stored>(),
        )
        .unwrap();
        assert_eq!(stored["properties"]["trace"]["$ref"], "#/definitions/Trace");
        assert!(stored["definitions"]["TraceNode"].is_object());
    }

    #[test]
    fn what_is_not_a_trace_does_not_match_the_schema() {
        let trace = &examples::traces()[0];
        let valid = serde_json::to_value(trace).unwrap();
        assert_eq!(errors(&valid), Vec::<String>::new());
        let broken = |change: &dyn Fn(&mut Json)| {
            let mut json = valid.clone();
            change(&mut json);
            assert!(!errors(&json).is_empty(), "accepted: {json}");
        };
        broken(&|j| j["result"]["unit"] = json!("UAH"));
        broken(&|j| j["result"]["value"] = json!(510.48));
        broken(&|j| {
            j.as_object_mut().unwrap().remove("reasons");
        });
        broken(&|j| j["label"] = json!("ПДФО"));
        broken(&|j| j["formula"]["op"] = json!("POW"));
        broken(&|j| j["formula"]["operand"] = json!("x"));
        broken(&|j| j["formula"]["scale"] = json!(29));
        broken(&|j| j["formula"]["mode"] = json!("NEAREST"));
        broken(&|j| j["formula"]["args"][0]["args"][1]["source"]["kind"] = json!("MEMORY"));
        broken(&|j| j["formula"]["args"][0]["args"][1]["source"]["path"] = json!("x"));
        broken(&|j| {
            j["formula"]["args"][0]["args"][1]["source"]
                .as_object_mut()
                .unwrap()
                .remove("validFrom");
        });
        broken(&|j| {
            j["children"][0].as_object_mut().unwrap().remove("key");
        });
        broken(&|j| j["children"][0]["reasons"][0]["params"]["income"] = json!("4500.00"));
        broken(&|j| j["tables"] = json!([{"code": "t", "columns": [], "rows": [[1]]}]));
        broken(&|j| j["tables"] = json!([{"code": "t", "columns": [{"key": "a"}], "rows": []}]));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(300))]

        /// Whatever the builder records matches the schema.
        #[test]
        fn random_traces_match_the_schema(e in props::expr()) {
            if let Some(trace) = props::random_trace(&e) {
                let json = serde_json::to_value(trace).unwrap();
                prop_assert_eq!(errors(&json), Vec::<String>::new());
            }
        }
    }
}
