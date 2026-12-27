//! `virno-pay`: the service and the commands of the operator. On the server they are run through
//! `deploy/virno-pay`, which passes the list of the databases of the program: the token of the bank
//! and the password of the program's administrator are never in one place.

use std::io::Read as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use chrono::NaiveDate;
use clap::{Parser, Subcommand};
use serde_json::Value;
use server::config::Secret;

use crate::access::{self, List};
use crate::bank::Bank;
use crate::desk::{Desk, Refusal, Standing, new_key};
use crate::packages::{self, Place};
use crate::store::{Client, Store};
use crate::web::{Service, client_page, router};
use crate::{DAY, Moment, date_text, now};

/// How often the worker looks for what is due.
const ROUND: Duration = Duration::from_secs(60);

#[derive(Parser)]
#[command(
    name = "virno-pay",
    about = "Щомісячна оплата virno через еквайринг monobank"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// The settings, from the environment (`deploy/compose.yml`).
struct Settings {
    /// The token of the acquiring; without it the payment is off.
    token: Option<Secret>,
    site: String,
    data: PathBuf,
    /// The list of the closed databases for the program.
    access: PathBuf,
    /// How long a database stays open after the paid time.
    grace: Moment,
}

impl Settings {
    fn read(env: &dyn Fn(&str) -> Option<String>) -> Result<Settings, String> {
        let text = |name: &str| {
            env(name)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let or = |name: &str, usual: &str| text(name).unwrap_or_else(|| usual.to_string());
        let days = or("VIRNO_PAY_GRACE_DAYS", "5");
        Ok(Settings {
            token: text("VIRNO_PAY_TOKEN").and_then(Secret::new),
            site: or("VIRNO_PAY_SITE", "https://virno.com.ua")
                .trim_end_matches('/')
                .to_string(),
            data: or("VIRNO_PAY_DATA", "/pay/pay.db").into(),
            access: or(access::FILE, "/access/access.json").into(),
            grace: DAY
                * days
                    .parse::<Moment>()
                    .ok()
                    .filter(|d| (0..=60).contains(d))
                    .ok_or("VIRNO_PAY_GRACE_DAYS: потрібне число днів від 0 до 60")?,
        })
    }

    fn desk(&self) -> Result<Option<Desk>, String> {
        let Some(token) = self.token.clone() else {
            return Ok(None);
        };
        Ok(Some(Desk::new(
            Store::open(&self.data)?,
            Bank::new(token),
            &self.site,
            self.grace,
        )))
    }
}

#[derive(Subcommand)]
enum Command {
    /// Сервіс оплати
    Serve {
        #[arg(long, default_value = "0.0.0.0:8080")]
        addr: SocketAddr,
    },
    /// Чи відповідає сервіс
    Health,
    /// Новий клієнт і його посилання на оплату
    Add {
        /// Назва бази або компанії
        title: String,
        /// Пакет: one, team, company, group
        #[arg(long, conflicts_with = "sum", required_unless_present = "sum")]
        package: Option<String>,
        /// Власна сума, гривень на місяць
        #[arg(long, value_parser = clap::value_parser!(i64).range(1..=1_000_000))]
        sum: Option<i64>,
        /// Клієнт працює на своєму сервері
        #[arg(long)]
        own: bool,
        /// Назва — це назва бази на нашому сервері: без оплати її буде закрито. Перелік баз
        /// (відповідь infobase.listAll) команда читає зі стандартного вводу
        #[arg(long, conflicts_with = "own")]
        base: bool,
        /// Скільки днів безкоштовно
        #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(i64).range(0..=3650))]
        days: i64,
        #[arg(long, default_value = "")]
        contact: String,
    },
    /// Усі клієнти
    List,
    /// Прив'язати замовлення із сайту до бази; перелік баз — на стандартному вводі, як у add --base
    Link { number: i64, title: String },
    /// Відкрити доступ до дати (оплата рахунком, домовленість)
    Until { number: i64, date: NaiveDate },
    /// Скасувати підписку: списань більше не буде
    Cancel { number: i64 },
}

pub fn run() -> ExitCode {
    let cli = Cli::parse();
    match work(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("virno-pay: {e}");
            ExitCode::FAILURE
        }
    }
}

fn work(cli: Cli) -> Result<(), String> {
    if let Command::Health = cli.command {
        return health();
    }
    let settings = Settings::read(&|name| std::env::var(name).ok())?;
    let desk = settings.desk()?;
    if let Command::Serve { addr } = cli.command {
        server::logging::init_json(None);
        return serve(addr, desk, settings.access);
    }
    let desk = desk.ok_or("оплату вимкнено: впишіть VIRNO_PAY_TOKEN у deploy/.env")?;
    let site = settings.site.as_str();
    match cli.command {
        Command::Add {
            title,
            package,
            sum,
            own,
            base,
            days,
            contact,
        } => {
            let place = if own { Place::Own } else { Place::Ours };
            let amount = match (&package, sum) {
                (Some(code), _) => packages::of(code)
                    .ok_or_else(|| {
                        let codes: Vec<&str> =
                            packages::all().iter().map(|p| p.code.as_str()).collect();
                        format!("немає пакета «{code}»; є {}", codes.join(", "))
                    })?
                    .price(place),
                (None, Some(sum)) => 100 * sum,
                (None, None) => return Err("вкажіть пакет або суму".into()),
            };
            let base = if base {
                Some(base_of(&bases()?, &title)?)
            } else {
                None
            };
            let created = now();
            let mut c = Client {
                number: 0,
                key: new_key()?,
                base,
                title,
                contact,
                package,
                place,
                amount,
                free_until: Some(created + days * DAY),
                paid_until: None,
                ordered: false,
                created,
            };
            c.number = desk.store().add(&c)?;
            println!("{}", about(&desk, &c)?);
            println!("  Посилання для оплати: {}", client_page(site, &c.key));
        }
        Command::List => {
            let clients = desk.store().clients()?;
            for c in clients {
                println!("{}", about(&desk, &c)?);
                println!("  {}", client_page(site, &c.key));
            }
        }
        Command::Link { number, title } => {
            let c = known(&desk, number)?;
            if c.place == Place::Own {
                return Err(format!(
                    "№ {number} працює на своєму сервері, бази тут немає"
                ));
            }
            let base = base_of(&bases()?, &title)?;
            // An order nobody paid gives the days of grace and no more.
            let free = c.free_until.or(c.paid_until.is_none().then(now));
            desk.store().link(number, &base, &title, free)?;
            println!("{}", about(&desk, &known(&desk, number)?)?);
        }
        Command::Until { number, date } => {
            known(&desk, number)?;
            // the whole day: until the midnight after it
            let next = date.succ_opt().ok_or("хибна дата")?;
            let until = kernel::business_time::day_start(next).timestamp() - 1;
            desk.store().free(number, until)?;
            println!("{}", about(&desk, &known(&desk, number)?)?);
        }
        Command::Cancel { number } => {
            let c = known(&desk, number)?;
            desk.cancel(&c, now()).map_err(|e| match e {
                Refusal::Told(e) | Refusal::Broken(e) => e,
            })?;
            println!("{}", about(&desk, &known(&desk, number)?)?);
        }
        Command::Serve { .. } | Command::Health => {}
    }
    Ok(())
}

/// The answer of `infobase.listAll` from the standard input.
fn bases() -> Result<Value, String> {
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .map_err(|e| format!("перелік баз: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("перелік баз: {e}"))
}

/// The id of the database `title`.
fn base_of(answer: &Value, title: &str) -> Result<String, String> {
    if let Some(e) = answer["error"]["message"].as_str() {
        return Err(e.to_string());
    }
    let bases = answer["result"]["bases"]
        .as_array()
        .ok_or("перелік баз: невідомий вигляд")?;
    bases
        .iter()
        .find(|b| b["name"] == title)
        .and_then(|b| b["id"].as_str())
        .map(str::to_string)
        .ok_or_else(|| format!("бази «{title}» немає; перелік баз: virno-base list"))
}

fn known(desk: &Desk, number: i64) -> Result<Client, String> {
    desk.store()
        .client(number)?
        .ok_or_else(|| format!("клієнта № {number} немає"))
}

/// The lines of a client in the list.
fn about(desk: &Desk, c: &Client) -> Result<String, String> {
    let subs = desk.store().subscriptions(c.number)?;
    let now = now();
    let mut text = format!(
        "№ {} {}: {} грн/міс, {}, {}",
        c.number,
        c.title,
        c.amount / 100,
        c.place.text(),
        Standing::of(c, &subs, now).text()
    );
    if let Some(until) = c.until() {
        text.push_str(&format!(" (до {})", date_text(until)));
    }
    match (&c.base, desk.closes(c)) {
        (Some(base), Some(end)) if end <= now => {
            text.push_str(&format!("\n  База {base}: доступ закрито"));
        }
        (Some(base), Some(end)) => text.push_str(&format!(
            "\n  База {base}: без оплати закриється {}",
            date_text(end)
        )),
        (Some(_), None) => {}
        (None, _) if c.place == Place::Ours => {
            text.push_str("\n  Базу не прив'язано: доступ не закривається");
        }
        (None, _) => {}
    }
    if !c.contact.is_empty() {
        text.push_str(&format!("\n  Контакт: {}", c.contact));
    }
    Ok(text)
}

fn health() -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .into();
    agent
        .get("http://127.0.0.1:8080/health")
        .call()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Writes the list of the closed databases if it changed.
fn publish(list: &List, file: &Path) -> Result<(), String> {
    if file.exists() && List::read(file).is_ok_and(|old| old == *list) {
        return Ok(());
    }
    list.write(file)?;
    tracing::info!(closed = list.closed.len(), "список закритих баз оновлено");
    Ok(())
}

/// One round of the worker: the bank, then the list. Without the bank nothing is closed.
pub fn round(desk: Option<&Desk>, access: &Path, now: Moment) -> Result<(), String> {
    let list = match desk {
        Some(desk) => {
            desk.round(now)?;
            desk.closed(now)?
        }
        None => List::default(),
    };
    publish(&list, access)
}

fn serve(addr: SocketAddr, desk: Option<Desk>, access: PathBuf) -> Result<(), String> {
    if desk.is_none() {
        tracing::info!("VIRNO_PAY_TOKEN не задано: оплату на сайті вимкнено, баз не закрито");
    }
    let service = Service::new(desk);
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(async move {
        tokio::spawn(rounds(service.clone(), access));
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| format!("{addr}: {e}"))?;
        axum::serve(listener, router(service))
            .with_graceful_shutdown(stopped())
            .await
            .map_err(|e| e.to_string())
    })
}

async fn rounds(service: Arc<Service>, access: PathBuf) {
    loop {
        let (service_, access_) = (service.clone(), access.clone());
        let got =
            tokio::task::spawn_blocking(move || round(service_.desk.as_ref(), &access_, now()))
                .await;
        match got {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::error!("{e}"),
            Err(e) => tracing::error!("{e}"),
        }
        tokio::select! {
            () = tokio::time::sleep(ROUND) => {}
            () = service.changed.notified() => {}
        }
    }
}

/// `docker compose` stops the container with SIGTERM.
async fn stopped() {
    let interrupt = tokio::signal::ctrl_c();
    #[cfg(unix)]
    if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! {
            _ = interrupt => {}
            _ = term.recv() => {}
        }
        return;
    }
    if let Err(e) = interrupt.await {
        tracing::warn!("{e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_database_is_found_by_its_name() {
        let answer = serde_json::json!({"result": {"bases": [
            {"id": "a", "name": "ТОВ «Приклад»"}, {"id": "b", "name": "ТОВ «Приклад» 2"},
        ]}});
        assert_eq!(base_of(&answer, "ТОВ «Приклад» 2").as_deref(), Ok("b"));
        assert!(base_of(&answer, "ТОВ").is_err());
        let refused = serde_json::json!({"error": {"message": "Неправильний пароль"}});
        let e = base_of(&refused, "ТОВ").unwrap_err();
        assert_eq!(e, "Неправильний пароль");
    }

    #[test]
    fn the_settings_have_their_usual_values_and_no_token() {
        let s = Settings::read(&|_| None).unwrap();
        assert!(s.token.is_none() && s.desk().unwrap().is_none());
        assert_eq!(
            (s.site.as_str(), s.grace),
            ("https://virno.com.ua", 5 * DAY)
        );
        // compose.yml passes an empty value for what deploy/.env does not name
        let s = Settings::read(&|_| Some(String::new())).unwrap();
        assert!(s.token.is_none());
        for bad in ["-1", "61", "п'ять"] {
            let env = |n: &str| (n == "VIRNO_PAY_GRACE_DAYS").then(|| bad.to_string());
            assert!(Settings::read(&env).is_err(), "{bad}");
        }
    }
}
