//! One identifier names one stored object: the rights to a card are checked by the type stored
//! under its identifier, so a caller cannot put their own object next to it under the same
//! identifier. A narrow role (as an Enterprise database brings) may choose an employee without
//! reading the card.

use engine::kernel::Id;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

const PORT: u16 = 17394;

async fn call(state: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let caller = Caller {
        token: token.map(str::to_string),
        ..Caller::local()
    };
    state
        .dispatch_as(body.to_string(), caller)
        .await
        .response
        .expect("a response")
}

#[track_caller]
fn result(v: Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

#[track_caller]
fn text(v: &Value) -> String {
    v.as_str().expect("a text").to_string()
}

/// A document cannot take the identifier of a card, nor a card that of a document; the card keeps
/// its own rights check.
#[tokio::test]
async fn an_object_does_not_take_the_identifier_of_another() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-object-ids-")
        .tempdir()
        .unwrap();
    let s = crate::app_client::with_admin(
        open_state(
            crate::app_client::build_app_with_roles(),
            Layout::new(dir.path()),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    )
    .with_auth(AuthMode::Required);
    let made = result(
        call(
            &s,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Ідентифікатори",
                   "template": "empty",
                   "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    let (base, anna) = (text(&made["id"]), text(&made["token"]));
    let saved = |kind: &str, name: &str, data: Value| {
        let params = json!({"type": kind, "item": {"name": name, "data": data}});
        let (s, anna) = (&s, &anna);
        async move { text(&result(call(s, Some(anna), "catalog.save", params).await)["id"]) }
    };
    let org = saved(
        "organization",
        "ТОВ «Вигадка»",
        json!({"kind": "LEGAL", "edrpou": "12345678"}),
    )
    .await;
    let employee = saved(
        "employee",
        "Бондар Ірина",
        json!({"org": org, "rnokpp": "1234567899"}),
    )
    .await;
    result(
        call(
            &s,
            Some(&anna),
            "role_fixture.save",
            json!({"role": {"code": "invoices_only", "name": "Лише рахунки", "includes": [],
                "grants": ["catalog:employee:CHOOSE", "catalog:organization:READ",
                           "catalog:counterparty:READ", "catalog:counterparty:CREATE",
                           "catalog:counterparty:EDIT",
                           "document:trade.customer_invoice:READ",
                           "document:trade.customer_invoice:CREATE",
                           "document:trade.customer_invoice:EDIT"]}}),
        )
        .await,
    );
    let oleg = text(
        &result(
            call(
                &s,
                Some(&anna),
                "user.create",
                json!({"name": "Олег Петренко", "password": crate::app_client::PASSWORD,
                       "roles": ["invoices_only"]}),
            )
            .await,
        )["id"],
    );
    let oleg = text(
        &result(
            call(
                &s,
                None,
                "auth.login",
                json!({"baseId": base, "userId": oleg, "password": crate::app_client::PASSWORD}),
            )
            .await,
        )["token"],
    );
    let read_card = json!({"type": "employee", "id": employee});
    let refused = call(&s, Some(&oleg), "catalog.get", read_card.clone()).await;
    assert_eq!(refused["error"]["code"], 1007, "{refused:#}");
    // The rights to a card's history are also checked by its stored type, whatever kind the call
    // names.
    for (entity, id, open) in [
        ("CATALOG", &employee, false),
        ("ORGANIZATION", &employee, false),
        ("ORGANIZATION", &org, true),
    ] {
        let v = call(
            &s,
            Some(&oleg),
            "audit.entry.list",
            json!({"entity": entity, "entityId": id}),
        )
        .await;
        assert_eq!(v.get("result").is_some(), open, "{entity}: {v:#}");
    }

    let invoice = |id: &str| {
        json!({"doc": {"id": id, "type": "trade.customer_invoice", "org": org,
                       "date": "2026-12-22", "version": 0, "header": {}, "tables": {}}})
    };
    let taken = call(&s, Some(&oleg), "doc.save", invoice(&employee)).await;
    assert_eq!(taken["error"]["code"], 1001, "{taken:#}");
    assert_eq!(
        taken["error"]["data"]["messages"][0]["field"], "id",
        "{taken:#}"
    );
    let refused = call(&s, Some(&oleg), "catalog.get", read_card).await;
    assert_eq!(refused["error"]["code"], 1007, "{refused:#}");

    // The other way round, and an identifier of nobody is free.
    let own = Id::new().to_string();
    result(call(&s, Some(&oleg), "doc.save", invoice(&own)).await);
    let taken = call(
        &s,
        Some(&oleg),
        "catalog.save",
        json!({"type": "counterparty", "item": {"id": own, "name": "ТОВ «Гамма»"}}),
    )
    .await;
    assert_eq!(taken["error"]["code"], 1001, "{taken:#}");
}
