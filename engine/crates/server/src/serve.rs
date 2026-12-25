//! Serving connections: every mode of the server (`ledgerd app`, `ledgerd serve`) accepts them here
//! ([`serve`]). `axum::serve` has no bound of its own on what a client may hold, so this module
//! sets its own ([`Limits`]): how many connections are open at once, how many of them one client
//! holds, how long one stays idle, how long the server waits for a body that does not come, and how
//! long a client may leave its answer unread.
//!
//! **Who the client is** ([`Clients`]). A connection belongs to the address it comes from. One from
//! a trusted proxy (`--trusted-proxy`) carries the requests of many people, so it belongs to the
//! client of its latest request (`X-Forwarded-For`, [`profile::client_ip`]) until the next one. A
//! proxy the server was not told about is one client, with one share for everybody behind it.
//!
//! An answer that takes long to compute or to read is not cut off: the time of a request in work
//! does not count, and an answer has as long as it needs while the client keeps reading it. A body
//! that takes long to come is not cut off either while it keeps coming ([`PacedBody`]).
//!
//! **A stop** waits for the requests in work, not for a client that says nothing ([`Progress`]).

use std::cell::Cell;
use std::collections::HashMap;
use std::convert::Infallible;
use std::future::Future;
use std::io::Write as _;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::pin::{Pin, pin};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, ready};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::ConnectInfo;
use axum::http::StatusCode;
use axum::response::IntoResponse as _;
use engine::error::BusyKind;
use hyper::body::{Body as HttpBody, Frame, Incoming, SizeHint};
use hyper::service::Service as _;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use rpc_kit::{Id, WireError};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::time::Sleep;

use crate::profile::{self, TrustedProxies};

/// What one server lets its clients hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The connections open at once (`OBLIK_CONNECTIONS`). The next ones are not refused: they wait
    /// in the queue of the system until one of these closes.
    pub connections: usize,
    /// How many of them one client holds (`OBLIK_CLIENT_CONNECTIONS`). The next one is refused at
    /// once: waiting, it would take the place of somebody else. With as many as
    /// [`Self::connections`] or more there is no such limit.
    pub per_client: usize,
    /// How long a connection may wait for a request, or for the rest of its headers.
    pub idle: Duration,
    /// How long a client may take nothing of an answer that waits for it.
    pub unread: Duration,
    /// How long the server waits for a body while nothing of it comes.
    pub silent: Duration,
    /// The pace of a body, in bytes a second: beyond [`Self::silent`] in all, the server waits for
    /// a body only as long as the bytes already here take at this pace.
    pub pace: u64,
    /// How long a stop waits for a connection that has no request in work and does not move; for
    /// one that moves, or whose client takes its answer, [`WHOLE_AT_STOP`] times longer.
    pub stopping: Duration,
}

impl Limits {
    /// The limits of `ledgerd`.
    ///
    /// * 512 connections: half of the 1024 files Linux lets a process open by default, so the
    ///   databases (each with several files) always open. A browser holds up to six connections, so
    ///   that is 85 people without a proxy, each with all six busy.
    /// * Half of them for one client: the other half always stays for the rest, and an office of 42
    ///   people behind one address (or a proxy the server was not told about) still fits.
    /// * 3 minutes idle: longer than the common reverse proxies keep an unused connection to the
    ///   server (Caddy 2 minutes, nginx 1), so it is the proxy that closes it, and it never sends a
    ///   request into a connection the server is closing.
    /// * 5 minutes unread: the system reports progress only when about a third of its send buffer
    ///   (at most 4 MiB) is free again, and that takes a link of 5 KiB/s nearly 5 minutes.
    /// * A body: a minute without a byte, as the browsers and the client wait for an answer, and 4
    ///   KiB/s. The biggest body (32 MB) passes over a link of the second generation, in two hours;
    ///   one sent a byte at a time ends with its first minute.
    /// * 10 seconds at a stop: longer than a pause of a live link, well within the 90 seconds after
    ///   which systemd kills the process.
    pub const SERVER: Limits = Limits {
        connections: 512,
        per_client: Limits::share_of(512),
        idle: Duration::from_secs(3 * 60),
        unread: Duration::from_secs(5 * 60),
        silent: Duration::from_secs(60),
        pace: 4 * 1024,
        stopping: Duration::from_secs(10),
    };

    /// The most connections a setting may ask for.
    pub const MAX_CONNECTIONS: usize = 65_536;

    /// The share of one client when no setting names it.
    pub const fn share_of(connections: usize) -> usize {
        connections.div_ceil(2)
    }

    /// These limits in a process that may open `files` files (`None` — as many as it wants): at
    /// most half of them go to the connections, the other half to the databases. The share of one
    /// client follows.
    fn within(self, files: Option<u64>) -> Limits {
        let Some(files) = files else {
            return self;
        };
        // saturate: more files than the address space counts are no limit
        let room = usize::try_from(files / 2).unwrap_or(usize::MAX).max(1);
        if self.connections <= room {
            return self;
        }
        Limits {
            connections: room,
            per_client: if self.per_client < self.connections {
                self.per_client.min(Limits::share_of(room))
            } else {
                self.per_client
            },
            ..self
        }
    }
}

/// How many files the system lets this process open; `None` where there is no such limit.
#[cfg(unix)]
fn files_allowed() -> Option<u64> {
    rustix::process::getrlimit(rustix::process::Resource::Nofile).current
}

#[cfg(not(unix))]
fn files_allowed() -> Option<u64> {
    None
}

/// The pause after an error of accepting that is not one of the connection (no free file
/// descriptors): the next attempt would fail at once.
const ACCEPT_PAUSE: Duration = Duration::from_secs(1);

/// How often the journal says that every connection, or the whole share of a client, is taken.
const FULL_NOTICE: Duration = Duration::from_secs(60);

/// Serves `router` on `listener` until `stop`, then lets the requests in work finish. A connection
/// from one of the `trusted` proxies counts for the client it forwards.
pub async fn serve(
    listener: TcpListener,
    router: Router,
    limits: Limits,
    trusted: TrustedProxies,
    stop: impl Future<Output = ()>,
) -> std::io::Result<()> {
    let files = files_allowed();
    let asked = limits.connections;
    let limits = limits.within(files);
    if limits.connections < asked {
        tracing::warn!(
            asked,
            connections = limits.connections,
            files,
            "з'єднань буде менше, ніж задано: половина файлів, які система дозволяє відкрити процесу, лишається базам. Щоб дати більше, підніміть межу відкритих файлів (LimitNOFILE служби, ulimit -n)"
        );
    }
    let slots = Arc::new(Semaphore::new(limits.connections));
    let clients = Arc::new(Clients::new(limits.per_client, trusted));
    // The receivers are the open connections: a change tells them to finish, and the channel is
    // closed when the last one has.
    let (stopping, connections) = watch::channel(());
    let mut stop = pin!(stop);
    let mut noticed = None;
    loop {
        let accepted = async {
            // The slot comes first: a connection nobody may serve yet stays in the system's queue
            // and takes no file descriptor.
            let slot = take_slot(&slots, limits.connections, &mut noticed).await?;
            Ok::<_, std::io::Error>((slot, accept(&listener).await))
        };
        let (slot, (stream, addr)) = tokio::select! {
            () = &mut stop => break,
            next = accepted => next?,
        };

        let place = match clients.connected(addr.ip()) {
            Ok(place) => place,
            Err(ShareTaken) => {
                refuse(stream);
                continue;
            }
        };
        tokio::spawn(connection(
            stream,
            addr,
            router.clone(),
            limits,
            Held { _slot: slot, place },
            connections.clone(),
        ));
    }
    drop(listener);
    drop(connections);
    stopping.send_replace(());
    stopping.closed().await;
    Ok(())
}

/// Waits for a free connection slot; `noticed` is when the journal last said there was none.
async fn take_slot(
    slots: &Arc<Semaphore>,
    all: usize,
    noticed: &mut Option<Instant>,
) -> std::io::Result<OwnedSemaphorePermit> {
    if let Ok(slot) = Arc::clone(slots).try_acquire_owned() {
        return Ok(slot);
    }
    if noticed.is_none_or(|at| at.elapsed() >= FULL_NOTICE) {
        *noticed = Some(Instant::now());
        tracing::warn!(
            connections = all,
            "усі з'єднання сервера зайняті: нові чекають, доки звільниться місце"
        );
    }
    Arc::clone(slots)
        .acquire_owned()
        .await
        .map_err(std::io::Error::other)
}

/// The next connection. An error of one connection is that client's; any other is logged and
/// tried again after [`ACCEPT_PAUSE`].
async fn accept(listener: &TcpListener) -> (TcpStream, SocketAddr) {
    use std::io::ErrorKind::{ConnectionAborted, ConnectionRefused, ConnectionReset};
    loop {
        match listener.accept().await {
            Ok(accepted) => return accepted,
            Err(e)
                if [ConnectionAborted, ConnectionRefused, ConnectionReset].contains(&e.kind()) => {}
            Err(e) => {
                tracing::error!("з'єднання не прийнято: {e}");
                tokio::time::sleep(ACCEPT_PAUSE).await;
            }
        }
    }
}

/// What a client over its share is told: 1009 `BUSY`, which the web client repeats on its own.
fn share_taken() -> Value {
    let busy = BusyKind::Busy;
    rpc_kit::failure(
        Id::null(),
        &WireError::busy(
            busy.code(),
            "Забагато одночасних з'єднань з вашої адреси. Спробуйте трохи згодом",
            busy.retry_after_ms(),
        ),
    )
}

/// Answers a client over its share and closes the connection. The answer is a courtesy: whatever
/// the system does not take at once is dropped, so such a client costs nothing.
fn refuse(stream: TcpStream) {
    let body = share_taken().to_string();
    let answer = format!(
        "HTTP/1.1 429 Too Many Requests\r\ncontent-type: application/json\r\n\
         content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let written = stream
        .into_std()
        .and_then(|mut stream| stream.write_all(answer.as_bytes()));
    if let Err(e) = written {
        tracing::debug!("відмову не надіслано: {e}");
    }
}

/// How many connections each client holds, and the proxies that speak for others.
struct Clients {
    limit: usize,
    trusted: TrustedProxies,
    held: Mutex<HeldByClients>,
}

#[derive(Default)]
struct HeldByClients {
    by_client: HashMap<IpAddr, usize>,
    /// When the journal last said that a client is over its share.
    noticed: Option<Instant>,
}

/// The client already holds its whole share.
#[derive(Debug, PartialEq, Eq)]
struct ShareTaken;

/// Whom a connection counts for.
enum Place {
    /// One client, for the whole connection.
    Client { _share: Share },
    /// A trusted proxy: the client of its latest request ([`Clients::forwarded`]).
    Proxy(Arc<Clients>),
}

/// One connection in the share of a client; dropped, it leaves the share.
struct Share {
    clients: Arc<Clients>,
    client: IpAddr,
}

impl Clients {
    fn new(limit: usize, trusted: TrustedProxies) -> Self {
        Clients {
            limit,
            trusted,
            held: Mutex::default(),
        }
    }

    fn held(&self) -> MutexGuard<'_, HeldByClients> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The place of a new connection from `peer`.
    fn connected(self: &Arc<Self>, peer: IpAddr) -> Result<Place, ShareTaken> {
        if self.trusted.contains(peer) {
            return Ok(Place::Proxy(self.clone()));
        }
        Ok(Place::Client {
            _share: self.share(peer)?,
        })
    }

    /// The share of the client whose `request` the trusted proxy at `peer` forwards; `None` for a
    /// request of a proxy itself (it names no client), which nothing limits.
    fn forwarded<B>(
        self: &Arc<Self>,
        peer: IpAddr,
        request: &hyper::Request<B>,
    ) -> Result<Option<Share>, ShareTaken> {
        let client = profile::client_ip(
            Some(peer),
            profile::forwarded_for(request.headers()),
            &self.trusted,
        );
        client
            .filter(|client| !self.trusted.contains(*client))
            .map(|client| self.share(client))
            .transpose()
    }

    /// Takes one connection of the share of the client at `ip`.
    fn share(self: &Arc<Self>, ip: IpAddr) -> Result<Share, ShareTaken> {
        let client = client_of(ip);
        let mut held = self.held();
        let count = held.by_client.entry(client).or_default();
        if *count >= self.limit {
            if held.noticed.is_none_or(|at| at.elapsed() >= FULL_NOTICE) {
                held.noticed = Some(Instant::now());
                tracing::warn!(
                    %client,
                    connections = self.limit,
                    "клієнт зайняв усі з'єднання, дозволені одній адресі: нові відхилено"
                );
            }
            return Err(ShareTaken);
        }
        *count += 1;
        drop(held);
        Ok(Share {
            clients: self.clone(),
            client,
        })
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        let mut held = self.clients.held();
        if let Some(count) = held.by_client.get_mut(&self.client) {
            *count -= 1;
            if *count == 0 {
                held.by_client.remove(&self.client);
            }
        }
    }
}

/// The address a client counts under. A provider gives a household a whole /64 of IPv6, so all of
/// it is one client.
fn client_of(ip: IpAddr) -> IpAddr {
    match profile::canonical(ip) {
        IpAddr::V6(v6) => {
            let [a, b, c, d, ..] = v6.segments();
            IpAddr::V6(Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0))
        }
        v4 @ IpAddr::V4(_) => v4,
    }
}

/// What an open connection holds until it closes.
struct Held {
    _slot: OwnedSemaphorePermit,
    place: Place,
}

/// Serves the requests of one connection.
async fn connection(
    stream: TcpStream,
    addr: SocketAddr,
    router: Router,
    limits: Limits,
    held: Held,
    mut stopping: watch::Receiver<()>,
) {
    let router = TowerToHyperService::new(router);
    // The share of the client whose request a proxy forwarded last. It is held past the answer:
    // only the next request proves that the proxy has taken all of that answer.
    let forwarded = Cell::new(None);
    let progress = Arc::new(Progress::default());
    let of_requests = Arc::clone(&progress);
    let service = hyper::service::service_fn(move |request: hyper::Request<Incoming>| {
        let in_work = InWork::new(&of_requests);
        let mut request =
            request.map(|body| PacedBody::new(body, &limits, Arc::clone(&of_requests)));
        let share = match &held.place {
            Place::Client { .. } => Ok(None),
            Place::Proxy(clients) => {
                forwarded.set(None);
                clients.forwarded(addr.ip(), &request)
            }
        };
        let answer = share.map(|share| {
            forwarded.set(share);
            request.extensions_mut().insert(ConnectInfo(addr));
            router.call(request)
        });
        async move {
            let answer = match answer {
                Ok(answer) => answer.await?,
                Err(ShareTaken) => {
                    (StatusCode::TOO_MANY_REQUESTS, axum::Json(share_taken())).into_response()
                }
            };
            Ok::<_, Infallible>(answer.map(|body| Answer {
                body,
                _in_work: in_work,
            }))
        }
    });
    let mut served = pin!(
        hyper::server::conn::http1::Builder::new()
            .timer(TokioTimer::new())
            // It runs while the connection waits for a request, too.
            .header_read_timeout(limits.idle)
            .serve_connection(
                TokioIo::new(ReadAnswers::new(
                    stream,
                    limits.unread,
                    Arc::clone(&progress)
                )),
                service
            )
    );
    let ended = tokio::select! {
        ended = &mut served => ended,
        _ = stopping.changed() => {
            served.as_mut().graceful_shutdown();
            tokio::select! {
                ended = &mut served => ended,
                () = progress.stands_still(limits.stopping) => {
                    tracing::debug!("з'єднання закрито: сервер зупиняється, а клієнт мовчить");
                    return;
                }
            }
        }
    };
    if let Err(e) = ended {
        // The client went away, sent no HTTP or exceeded a limit.
        tracing::debug!("з'єднання закрито: {e}");
    }
}

/// What one connection is doing, for a stop of the server ([`Progress::stands_still`]).
#[derive(Default)]
struct Progress {
    /// The requests in work: from the end of the headers until the last byte of the answer is
    /// handed over to be sent.
    in_work: AtomicUsize,
    /// A request in work waits for the rest of its body.
    body_awaited: AtomicBool,
    /// Bytes of an answer wait for the client to take them.
    answer_awaited: AtomicBool,
    /// Grows with every part of a body received and every part of an answer sent.
    moved: AtomicU64,
}

impl Progress {
    fn moved(&self) {
        self.moved.fetch_add(1, Ordering::Relaxed);
    }

    /// Whether the server itself is busy with a request: neither the body nor the reader of the
    /// answer is waited for.
    fn computing(&self) -> bool {
        self.in_work.load(Ordering::Relaxed) > 0
            && !self.body_awaited.load(Ordering::Relaxed)
            && !self.answer_awaited.load(Ordering::Relaxed)
    }

    /// Ends once the connection has only waited for its client, and nothing has come or gone, for
    /// `limit`; or once it has waited [`WHOLE_AT_STOP`] times that in all, for a client that moves
    /// a little at a time or takes its answer, since the system reports the progress of a sending
    /// in large steps. The time the server computes does not count.
    async fn stands_still(&self, limit: Duration) {
        let mut seen = self.moved.load(Ordering::Relaxed);
        let mut still = Duration::ZERO;
        let mut whole = Duration::ZERO;
        loop {
            let since = Instant::now();
            tokio::time::sleep(limit / 10).await;
            if self.computing() {
                still = Duration::ZERO;
                continue;
            }
            let waited = since.elapsed();
            whole += waited;
            still += waited;
            let moved = self.moved.load(Ordering::Relaxed);
            if moved != seen {
                seen = moved;
                still = Duration::ZERO;
            }
            let silent = still >= limit && !self.answer_awaited.load(Ordering::Relaxed);
            if silent || whole >= limit * WHOLE_AT_STOP {
                return;
            }
        }
    }
}

/// How many times longer than for a silent client a stop waits for one that moves.
const WHOLE_AT_STOP: u32 = 6;

/// A request in work, counted in [`Progress`] until it is dropped.
struct InWork(Arc<Progress>);

impl InWork {
    fn new(progress: &Arc<Progress>) -> Self {
        progress.in_work.fetch_add(1, Ordering::Relaxed);
        InWork(Arc::clone(progress))
    }
}

impl Drop for InWork {
    fn drop(&mut self) {
        self.0.in_work.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The body of an answer; its request is in work until all of it is handed over to be sent.
struct Answer {
    body: axum::body::Body,
    _in_work: InWork,
}

impl HttpBody for Answer {
    type Data = axum::body::Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        Pin::new(&mut self.body).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// The body of a request came slower than [`Limits::silent`] and [`Limits::pace`] allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BodyTooSlow;

impl std::fmt::Display for BodyTooSlow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the body of the request comes too slowly")
    }
}

impl std::error::Error for BodyTooSlow {}

/// The body of a request. Reading it fails with [`BodyTooSlow`] when the client sends nothing for
/// [`Limits::silent`], or when the server has waited for it longer in all than that plus the time
/// the received bytes take at [`Limits::pace`]. Only the time a reader waits for the client counts,
/// so a body that waits for its turn or a request in work loses nothing.
struct PacedBody<B> {
    body: B,
    silent: Duration,
    pace: u64,
    progress: Arc<Progress>,
    received: u64,
    /// The time already spent waiting for the client.
    waited: Duration,
    /// The wait under way: since when, and when it ends.
    waiting: Option<(Instant, Pin<Box<Sleep>>)>,
}

impl<B> PacedBody<B> {
    fn new(body: B, limits: &Limits, progress: Arc<Progress>) -> Self {
        PacedBody {
            body,
            silent: limits.silent,
            pace: limits.pace.max(1),
            progress,
            received: 0,
            waited: Duration::ZERO,
            waiting: None,
        }
    }

    /// How long the wait that starts now may last.
    fn patience(&self) -> Duration {
        let earned = self.silent + Duration::from_secs(self.received / self.pace);
        // saturate: nothing is left of the time
        self.silent.min(earned.saturating_sub(self.waited))
    }

    fn wait_ended(&mut self) {
        if let Some((since, _)) = self.waiting.take() {
            self.waited += since.elapsed();
            self.progress.body_awaited.store(false, Ordering::Relaxed);
        }
    }
}

impl<B> Drop for PacedBody<B> {
    fn drop(&mut self) {
        self.wait_ended();
    }
}

impl<B: HttpBody<Data = axum::body::Bytes> + Unpin> HttpBody for PacedBody<B>
where
    B::Error: Into<axum::BoxError>,
{
    type Data = axum::body::Bytes;
    type Error = axum::BoxError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        if let Poll::Ready(frame) = Pin::new(&mut self.body).poll_frame(cx) {
            self.wait_ended();
            self.progress.moved();
            if let Some(Ok(frame)) = &frame
                && let Some(data) = frame.data_ref()
            {
                // saturate: no part of a body is longer than u64 counts
                self.received += u64::try_from(data.len()).unwrap_or(u64::MAX);
            }
            return Poll::Ready(frame.map(|f| f.map_err(Into::into)));
        }
        let patience = self.patience();
        let (_, end) = self
            .waiting
            .get_or_insert_with(|| (Instant::now(), Box::pin(tokio::time::sleep(patience))));
        let ended = end.as_mut().poll(cx);
        self.progress.body_awaited.store(true, Ordering::Relaxed);
        ready!(ended);
        Poll::Ready(Some(Err(Box::new(BodyTooSlow))))
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// A stream whose writes fail once the peer has taken nothing for `limit` while bytes were waiting
/// for it. Any progress starts the time again.
struct ReadAnswers<S> {
    stream: S,
    limit: Duration,
    /// Set while a write waits for the peer.
    deadline: Option<Pin<Box<Sleep>>>,
    progress: Arc<Progress>,
}

impl<S> ReadAnswers<S> {
    fn new(stream: S, limit: Duration, progress: Arc<Progress>) -> Self {
        ReadAnswers {
            stream,
            limit,
            deadline: None,
            progress,
        }
    }

    fn sent(&self, written: &Poll<std::io::Result<usize>>) {
        if matches!(written, Poll::Ready(Ok(n)) if *n > 0) {
            self.progress.moved();
        }
    }

    /// The outcome of a write: itself when it is ready, an error when it has waited too long.
    fn watched<T>(
        &mut self,
        cx: &mut Context<'_>,
        written: Poll<std::io::Result<T>>,
    ) -> Poll<std::io::Result<T>> {
        if written.is_ready() {
            self.deadline = None;
            self.progress.answer_awaited.store(false, Ordering::Relaxed);
            return written;
        }
        self.progress.answer_awaited.store(true, Ordering::Relaxed);
        let limit = self.limit;
        let deadline = self
            .deadline
            .get_or_insert_with(|| Box::pin(tokio::time::sleep(limit)));
        ready!(deadline.as_mut().poll(cx));
        Poll::Ready(Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "the client does not read its answer",
        )))
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for ReadAnswers<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for ReadAnswers<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let written = Pin::new(&mut self.stream).poll_write(cx, buf);
        self.sent(&written);
        self.watched(cx, written)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[std::io::IoSlice<'_>],
    ) -> Poll<std::io::Result<usize>> {
        let written = Pin::new(&mut self.stream).poll_write_vectored(cx, bufs);
        self.sent(&written);
        self.watched(cx, written)
    }

    /// As the stream does: without it the large parts of a body would be copied into one buffer.
    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let flushed = Pin::new(&mut self.stream).poll_flush(cx);
        self.watched(cx, flushed)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let closed = Pin::new(&mut self.stream).poll_shutdown(cx);
        self.watched(cx, closed)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::routing::{get, post};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    use super::*;

    const BIG: usize = 32 * 1024 * 1024;
    const SECOND: Duration = Duration::from_secs(1);

    /// Limits no test reaches.
    const WIDE: Limits = Limits {
        connections: 100,
        per_client: 100,
        idle: Duration::from_secs(60),
        unread: Duration::from_secs(60),
        silent: Duration::from_secs(60),
        pace: 1,
        stopping: Duration::from_secs(60),
    };

    /// A body of [`BIG`] bytes that counts while it is alive.
    struct Held(Arc<AtomicUsize>, Vec<u8>);

    impl AsRef<[u8]> for Held {
        fn as_ref(&self) -> &[u8] {
            &self.1
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }

    struct Server {
        addr: SocketAddr,
        /// The big answers not sent yet.
        waiting: Arc<AtomicUsize>,
        stop: tokio::sync::oneshot::Sender<()>,
        ended: tokio::task::JoinHandle<std::io::Result<()>>,
    }

    async fn server(limits: Limits) -> Server {
        server_behind(limits, &[]).await
    }

    /// [`server`] that trusts the proxies `trusted`.
    async fn server_behind(limits: Limits, trusted: &[&str]) -> Server {
        let trusted = TrustedProxies::parse(trusted).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let waiting = Arc::new(AtomicUsize::new(0));
        let count = waiting.clone();
        let router = Router::new()
            .route(
                "/peer",
                get(|ConnectInfo(a): ConnectInfo<SocketAddr>| async move { a.to_string() }),
            )
            .route(
                "/slow",
                get(|| async {
                    tokio::time::sleep(3 * SECOND).await;
                    "done"
                }),
            )
            .route(
                "/length",
                post(|body: axum::body::Body| async move {
                    match axum::body::to_bytes(body, usize::MAX).await {
                        Ok(all) => (StatusCode::OK, all.len().to_string()),
                        Err(e) => (StatusCode::REQUEST_TIMEOUT, e.to_string()),
                    }
                }),
            )
            .route(
                "/big",
                get(move || async move {
                    count.fetch_add(1, Ordering::SeqCst);
                    axum::body::Bytes::from_owner(Held(count, vec![b'x'; BIG]))
                }),
            );
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let ended = tokio::spawn(serve(listener, router, limits, trusted, async move {
            stopped.await.unwrap();
        }));
        Server {
            addr,
            waiting,
            stop,
            ended,
        }
    }

    async fn ask(addr: SocketAddr, path: &str) -> TcpStream {
        let mut c = TcpStream::connect(addr).await.unwrap();
        ask_on(&mut c, path, "").await;
        c
    }

    /// A request with the lines of `headers` on an open connection.
    async fn ask_on(c: &mut TcpStream, path: &str, headers: &str) {
        let request = format!("GET {path} HTTP/1.1\r\nHost: x\r\n{headers}\r\n");
        c.write_all(request.as_bytes()).await.unwrap();
    }

    /// A connection from the local address `from` (all of 127.0.0.0/8 is this machine).
    #[cfg(target_os = "linux")]
    async fn ask_from(from: &str, addr: SocketAddr, path: &str) -> TcpStream {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket
            .bind(SocketAddr::new(from.parse().unwrap(), 0))
            .unwrap();
        let mut c = socket.connect(addr).await.unwrap();
        ask_on(&mut c, path, "").await;
        c
    }

    /// The first answer of `c`, whole.
    async fn answer(c: &mut TcpStream) -> String {
        let mut got = Vec::new();
        loop {
            let text = String::from_utf8_lossy(&got).into_owned();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let size = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length: "))
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                if body.len() >= size {
                    return body.to_string();
                }
            }
            assert_ne!(c.read_buf(&mut got).await.unwrap(), 0, "closed: {text}");
        }
    }

    /// Whether `f` is done within a second.
    async fn soon<T>(f: impl Future<Output = T>) -> bool {
        tokio::time::timeout(SECOND, f).await.is_ok()
    }

    /// A handler sees the address of its client, and one connection serves many requests.
    #[tokio::test]
    async fn a_connection_serves_requests_with_the_address_of_the_client() {
        let s = server(WIDE).await;
        let mut c = ask(s.addr, "/peer").await;
        let own = c.local_addr().unwrap().to_string();
        assert_eq!(answer(&mut c).await, own);
        c.write_all(b"GET /peer HTTP/1.1\r\nHost: x\r\n\r\n")
            .await
            .unwrap();
        assert_eq!(answer(&mut c).await, own);
    }

    /// A connection over the limit waits, and is served once another closes.
    #[tokio::test]
    async fn connections_over_the_limit_wait() {
        let s = server(Limits {
            connections: 2,
            ..WIDE
        })
        .await;
        let mut first = ask(s.addr, "/peer").await;
        let mut second = ask(s.addr, "/peer").await;
        answer(&mut first).await;
        answer(&mut second).await;
        let mut third = ask(s.addr, "/peer").await;
        assert!(!soon(answer(&mut third)).await);
        drop(first);
        answer(&mut third).await;
    }

    /// One client holds its whole share; the next connection from it is refused at once, while
    /// another client is served. A closed connection gives its place back.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_client_does_not_take_the_places_of_others() {
        let s = server(Limits {
            connections: 4,
            per_client: 2,
            ..WIDE
        })
        .await;
        let mut first = ask(s.addr, "/peer").await;
        let mut second = ask(s.addr, "/peer").await;
        answer(&mut first).await;
        answer(&mut second).await;

        for _ in 0..10 {
            let mut over = TcpStream::connect(s.addr).await.unwrap();
            let mut said = String::new();
            over.read_to_string(&mut said).await.unwrap();
            assert!(said.starts_with("HTTP/1.1 429 "), "{said}");
            assert!(said.contains("\"code\":1009"), "{said}");
        }
        let mut other = ask_from("127.0.0.2", s.addr, "/peer").await;
        assert!(answer(&mut other).await.starts_with("127.0.0.2:"));

        drop(first);
        tokio::time::sleep(SECOND / 5).await;
        let mut again = ask(s.addr, "/peer").await;
        assert!(answer(&mut again).await.starts_with("127.0.0.1:"));
    }

    /// Behind a trusted proxy the share belongs to the client the proxy names, not to the proxy:
    /// the third request at once of one client is refused, and the same connection then serves
    /// another client. The proxy itself has no share.
    #[tokio::test]
    async fn behind_a_proxy_the_share_is_of_the_client_it_names() {
        let s = server_behind(
            Limits {
                per_client: 2,
                ..WIDE
            },
            &["127.0.0.1"],
        )
        .await;
        let one = "X-Forwarded-For: 203.0.113.7\r\n";
        let mut busy = Vec::new();
        for _ in 0..2 {
            let mut c = TcpStream::connect(s.addr).await.unwrap();
            ask_on(&mut c, "/peer", one).await;
            answer(&mut c).await;
            busy.push(c);
        }

        let mut shared = TcpStream::connect(s.addr).await.unwrap();
        ask_on(&mut shared, "/peer", one).await;
        assert_eq!(answer(&mut shared).await, share_taken().to_string());
        ask_on(&mut shared, "/peer", "X-Forwarded-For: 203.0.113.8\r\n").await;
        assert!(answer(&mut shared).await.starts_with("127.0.0.1:"));
        for _ in 0..3 {
            let mut own = ask(s.addr, "/peer").await;
            assert!(answer(&mut own).await.starts_with("127.0.0.1:"));
            busy.push(own);
        }

        // A client over its share goes on with the connections it already has.
        ask_on(&mut busy[0], "/peer", one).await;
        assert!(answer(&mut busy[0]).await.starts_with("127.0.0.1:"));
        // Another client on one of them gives that place back.
        ask_on(&mut busy[1], "/peer", "X-Forwarded-For: 203.0.113.9\r\n").await;
        answer(&mut busy[1]).await;
        ask_on(&mut shared, "/peer", one).await;
        assert!(answer(&mut shared).await.starts_with("127.0.0.1:"));
    }

    /// The addresses of one household are one client.
    #[test]
    fn a_client_is_an_address_of_ipv4_or_a_network_of_ipv6() {
        let of = |ip: &str| client_of(ip.parse().unwrap()).to_string();
        assert_eq!(of("203.0.113.7"), "203.0.113.7");
        assert_eq!(of("::ffff:203.0.113.7"), "203.0.113.7");
        assert_eq!(of("2001:db8:1:2:3::9"), "2001:db8:1:2::");
        assert_eq!(of("2001:db8:1:2:4::1"), "2001:db8:1:2::");
        assert_eq!(of("2001:db8:1:3::1"), "2001:db8:1:3::");
    }

    /// A client that does not read its answer is dropped with the answer; one that reads it slowly
    /// gets all of it, though that takes several times the limit.
    #[tokio::test]
    async fn an_answer_nobody_reads_is_dropped() {
        let s = server(Limits {
            unread: 2 * SECOND,
            ..WIDE
        })
        .await;
        let mut slow = ask(s.addr, "/big").await;
        let _silent = ask(s.addr, "/big").await;
        let mut buf = vec![0; BIG / 16];
        let mut got = 0;
        while got < BIG {
            slow.read_exact(&mut buf).await.unwrap();
            got += buf.len();
            tokio::time::sleep(SECOND / 2).await;
        }
        while s.waiting.load(Ordering::SeqCst) > 0 {
            tokio::time::sleep(SECOND / 10).await;
        }
    }

    /// A connection with no request is closed after the idle time; a request that takes longer
    /// than that is answered.
    #[tokio::test]
    async fn an_idle_connection_is_closed_and_a_long_request_is_not() {
        let s = server(Limits {
            idle: SECOND,
            ..WIDE
        })
        .await;
        let mut idle = TcpStream::connect(s.addr).await.unwrap();
        let mut half = TcpStream::connect(s.addr).await.unwrap();
        half.write_all(b"GET /peer HT").await.unwrap();
        let mut slow = ask(s.addr, "/slow").await;
        assert_eq!(answer(&mut slow).await, "done");
        for c in [&mut idle, &mut half, &mut slow] {
            let mut rest = Vec::new();
            tokio::time::timeout(10 * SECOND, c.read_to_end(&mut rest))
                .await
                .unwrap()
                .unwrap();
        }
    }

    /// A `POST` of a body of `length` bytes that sends only `head` of it.
    async fn send(addr: SocketAddr, path: &str, length: usize, head: &[u8]) -> TcpStream {
        let mut c = TcpStream::connect(addr).await.unwrap();
        let request =
            format!("POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {length}\r\n\r\n");
        c.write_all(request.as_bytes()).await.unwrap();
        c.write_all(head).await.unwrap();
        c
    }

    /// Everything `c` still gets until the server closes it, within 10 seconds.
    async fn rest(mut c: TcpStream) -> String {
        let mut rest = Vec::new();
        tokio::time::timeout(10 * SECOND, c.read_to_end(&mut rest))
            .await
            .expect("still open")
            .unwrap();
        String::from_utf8_lossy(&rest).into_owned()
    }

    /// A body that stops coming, or comes a byte at a time, ends with the connection; one that is
    /// slow but keeps its pace is read whole, though that takes several times the limit; a request
    /// that is computed for longer than the limit after its body is answered.
    #[tokio::test]
    async fn a_body_that_does_not_come_is_not_waited_for() {
        let s = server(Limits {
            silent: SECOND,
            pace: 1000,
            ..WIDE
        })
        .await;
        let silent = send(s.addr, "/length", 10, b"{").await;
        let nothing = send(s.addr, "/length", 10, b"").await;
        let unread = send(s.addr, "/peer", 10, b"{").await;
        let mut drip = send(s.addr, "/length", 1000, b"{").await;
        let drip = tokio::spawn(async move {
            let started = Instant::now();
            while drip.write_all(b"x").await.is_ok() && started.elapsed() < 10 * SECOND {
                tokio::time::sleep(SECOND / 5).await;
            }
            started.elapsed()
        });
        let mut slow = send(s.addr, "/length", 8000, b"").await;
        for _ in 0..8 {
            tokio::time::sleep(SECOND / 2).await;
            slow.write_all(&[b'x'; 1000]).await.unwrap();
        }
        assert_eq!(answer(&mut slow).await, "8000");
        for c in [silent, nothing] {
            let said = rest(c).await;
            assert!(said.starts_with("HTTP/1.1 408 "), "{said}");
        }
        assert!(rest(unread).await.starts_with("HTTP/1.1 405 "));
        assert!(drip.await.unwrap() < 5 * SECOND);

        let mut long = ask(s.addr, "/slow").await;
        assert_eq!(answer(&mut long).await, "done");
    }

    /// A stop does not wait for a client that says nothing, wherever it fell silent: before its
    /// request, inside the headers, inside the body or while its answer waits. The request in work
    /// is answered.
    #[tokio::test]
    async fn a_stop_does_not_wait_for_a_silent_client() {
        let s = server(Limits {
            stopping: SECOND / 2,
            ..WIDE
        })
        .await;
        let _new = TcpStream::connect(s.addr).await.unwrap();
        let mut half = TcpStream::connect(s.addr).await.unwrap();
        half.write_all(b"GET /peer HT").await.unwrap();
        let _body = send(s.addr, "/length", 10, b"{").await;
        let _unread = ask(s.addr, "/big").await;
        let mut busy = ask(s.addr, "/slow").await;
        tokio::time::sleep(SECOND / 2).await;
        s.stop.send(()).unwrap();
        assert_eq!(answer(&mut busy).await, "done");
        tokio::time::timeout(5 * SECOND, s.ended)
            .await
            .expect("the stop waits for silent clients")
            .unwrap()
            .unwrap();
    }

    /// Nor does it wait without end for one that keeps moving a little at a time.
    #[tokio::test]
    async fn a_stop_does_not_wait_for_a_trickle() {
        let s = server(Limits {
            stopping: SECOND / 2,
            ..WIDE
        })
        .await;
        let mut slow = send(s.addr, "/length", 1000, b"{").await;
        let trickle = tokio::spawn(async move {
            while slow.write_all(b" ").await.is_ok() {
                tokio::time::sleep(SECOND / 10).await;
            }
        });
        tokio::time::sleep(SECOND / 2).await;
        s.stop.send(()).unwrap();
        tokio::time::timeout(10 * SECOND, s.ended)
            .await
            .expect("the stop waits for a client that sends a byte at a time")
            .unwrap()
            .unwrap();
        trickle.abort();
    }

    /// The connections take at most half of the files the process may open, and the share of one
    /// client follows, unless there is none.
    #[test]
    fn the_connections_leave_files_for_the_databases() {
        let of = |connections, per_client, files| {
            let l = Limits {
                connections,
                per_client,
                ..WIDE
            }
            .within(files);
            (l.connections, l.per_client)
        };
        assert_eq!(of(512, 256, Some(1024)), (512, 256));
        assert_eq!(of(512, 256, None), (512, 256));
        assert_eq!(of(512, 256, Some(256)), (128, 64));
        assert_eq!(of(512, 20, Some(256)), (128, 20));
        assert_eq!(of(2000, 2000, Some(1024)), (512, 2000));
        assert_eq!(of(512, 256, Some(1)), (1, 1));
        #[cfg(unix)]
        assert!(files_allowed().is_none_or(|n| n > 0));
    }

    /// A stop answers the requests in work, closes the idle connections and ends.
    #[tokio::test]
    async fn a_stop_waits_for_the_requests_in_work() {
        let s = server(WIDE).await;
        let mut idle = ask(s.addr, "/peer").await;
        answer(&mut idle).await;
        let mut busy = ask(s.addr, "/slow").await;
        tokio::time::sleep(SECOND).await;
        s.stop.send(()).unwrap();
        assert_eq!(answer(&mut busy).await, "done");
        s.ended.await.unwrap().unwrap();
        assert!(TcpStream::connect(s.addr).await.is_err());
    }
}
