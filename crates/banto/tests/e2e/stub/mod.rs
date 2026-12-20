//! A stand-in for the model API, in the test process.
//!
//! Real agents run against it (Claude over the Messages API, Codex over the
//! Responses API, agy over the Gemini API) so a scenario controls what the "model" says and the agent
//! under test is the real one. It listens on a free 127.0.0.1 port.
//!
//! A scenario hands it rules: "to a request like this, answer like that". A
//! request no rule covers gets a harmless minimal text answer and is recorded
//! (`Stub::unscripted`), not failed: an agent that adds one more side request
//! in a release must not turn every scenario red. A scenario that fails prints
//! `Stub::describe_unscripted` and the proxy's hits after the screen, from the
//! stub's drop, which is where such a request shows.
//!
//! Nothing here prints or stores a request body (it holds the agent's own
//! instructions, and CI logs are public). A `RequestRecord` carries the kind,
//! the size, and which watched markers were present.

mod http;
mod reply;
mod request;
#[cfg(test)]
mod selftest;

use std::io::{self, BufReader};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub use reply::{FALLBACK_TEXT, Reply};
pub use request::{Api, RequestKind};

use reply::GeminiWire;
use request::{Digest, Target};

/// Which requests a rule answers. Every condition set must hold.
#[derive(Clone, Debug)]
pub struct When {
    api: Option<Api>,
    /// `Main` unless widened: a script written for the agent's loop should not
    /// be spent on a title or classifier request.
    kind: Option<RequestKind>,
    fresh_contains: Vec<String>,
    anywhere_contains: Vec<String>,
    tool_offered: Option<String>,
    fresh_tool_result: Option<bool>,
}

impl Default for When {
    fn default() -> Self {
        Self {
            api: None,
            kind: Some(RequestKind::Main),
            fresh_contains: Vec::new(),
            anywhere_contains: Vec::new(),
            tool_offered: None,
            fresh_tool_result: None,
        }
    }
}

impl When {
    /// Only requests in this wire format.
    pub fn api(mut self, api: Api) -> Self {
        self.api = Some(api);
        self
    }

    /// Only this kind of request instead of `Main`.
    pub fn kind(mut self, kind: RequestKind) -> Self {
        self.kind = Some(kind);
        self
    }

    /// Requests of any kind, side requests included.
    pub fn any_kind(mut self) -> Self {
        self.kind = None;
        self
    }

    /// The text after the last assistant message contains this. Not the last
    /// message alone: see `Digest::fresh_text`.
    pub fn fresh_contains(mut self, s: impl Into<String>) -> Self {
        self.fresh_contains.push(s.into());
        self
    }

    /// The conversation or the agent's instructions contain this anywhere:
    /// how one member's request is told from another's.
    pub fn anywhere_contains(mut self, s: impl Into<String>) -> Self {
        self.anywhere_contains.push(s.into());
        self
    }

    /// The request offers a tool with this name.
    pub fn tool_offered(mut self, name: impl Into<String>) -> Self {
        self.tool_offered = Some(name.into());
        self
    }

    /// Whether the fresh items hold a tool result.
    pub fn fresh_tool_result(mut self, yes: bool) -> Self {
        self.fresh_tool_result = Some(yes);
        self
    }

    fn matches(&self, d: &Digest) -> bool {
        self.api.is_none_or(|a| a == d.api)
            && self.kind.is_none_or(|k| k == d.kind)
            && self.fresh_contains.iter().all(|s| d.fresh_text.contains(s))
            && self
                .anywhere_contains
                .iter()
                .all(|s| d.all_text.contains(s))
            && self
                .tool_offered
                .as_ref()
                .is_none_or(|t| d.tools.iter().any(|n| n == t))
            && self
                .fresh_tool_result
                .is_none_or(|want| want == d.fresh_has_tool_result)
    }
}

/// "To a request like `when`, answer `reply`".
#[derive(Clone, Debug)]
pub struct Rule {
    when: When,
    reply: Reply,
    once: bool,
    delay: Duration,
}

impl Rule {
    pub fn new(when: When, reply: Reply) -> Self {
        Self {
            when,
            reply,
            once: false,
            delay: Duration::ZERO,
        }
    }

    /// Answers one request, then steps aside for the next rule that matches.
    pub fn once(mut self) -> Self {
        self.once = true;
        self
    }

    /// Holds the answer back, so a busy state lasts long enough to be seen.
    pub fn delayed(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

/// What the stub kept of one request. No text from the body.
#[derive(Clone, Debug)]
pub struct RequestRecord {
    pub n: usize,
    pub api: Option<Api>,
    pub method: String,
    pub path: String,
    pub kind: RequestKind,
    pub body_len: usize,
    pub stream: bool,
    pub model: Option<String>,
    /// The offered tools' names, a namespace's own name and then its tools'
    /// (Codex), as the model would see them.
    pub tools: Vec<String>,
    /// Each tool a Gemini request declared with the arguments its schema requires
    /// and their types: what a lab prints to learn the name and the shape of a tool
    /// agy offers, so that a scenario can call it. Empty for any other request.
    pub declared: Vec<(String, Vec<(String, String)>)>,
    /// False when the body was not JSON.
    pub parsed: bool,
    /// Labels of watched markers found after the last assistant message.
    pub fresh_markers: Vec<String>,
    /// Labels of watched markers found anywhere in the request.
    pub any_markers: Vec<String>,
    pub fresh_has_tool_result: bool,
    /// The index of the rule that answered, in the order they were added;
    /// `None` for the minimal fallback or a request that is not a model call.
    pub rule: Option<usize>,
    /// What was answered: `text`, `tool:<name>`, `fallback`, or `404`.
    pub answered: String,
}

impl RequestRecord {
    /// A request that wanted a model answer and no rule covered.
    pub fn is_unscripted(&self) -> bool {
        self.api.is_some() && self.rule.is_none()
    }
}

/// A connection that tried to go through the stub's refusing proxy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyHit {
    pub method: String,
    /// `host:port` for a `CONNECT`, the request target otherwise.
    pub target: String,
}

struct RuleSlot {
    rule: Rule,
    spent: bool,
}

#[derive(Default)]
struct Inner {
    rules: Vec<RuleSlot>,
    markers: Vec<(String, String)>,
    records: Vec<RequestRecord>,
    proxy_hits: Vec<ProxyHit>,
}

struct Shared {
    inner: Mutex<Inner>,
    changed: Condvar,
    stop: AtomicBool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic in one connection thread must not hide the records from the
        // scenario that is about to report on them.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub struct Stub {
    shared: Arc<Shared>,
    port: u16,
    proxy_port: u16,
    threads: Vec<JoinHandle<()>>,
}

impl Stub {
    pub fn start() -> io::Result<Self> {
        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner::default()),
            changed: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let api = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let proxy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let (port, proxy_port) = (api.local_addr()?.port(), proxy.local_addr()?.port());
        let threads = vec![
            spawn_acceptor(api, shared.clone(), serve_api),
            spawn_acceptor(proxy, shared.clone(), serve_proxy),
        ];
        Ok(Self {
            shared,
            port,
            proxy_port,
            threads,
        })
    }

    /// `ANTHROPIC_BASE_URL` for Claude.
    pub fn anthropic_base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// `GOOGLE_GEMINI_BASE_URL` for agy.
    pub fn gemini_base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// `base_url` of Codex's `[model_providers.<id>]`.
    pub fn openai_base_url(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }

    /// A proxy that refuses everything and records where each connection was
    /// headed. It sees only traffic that honours `HTTP(S)_PROXY`: a child
    /// process such as a git over SSH goes around it.
    pub fn proxy_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.proxy_port)
    }

    pub fn add_rule(&self, rule: Rule) {
        self.shared
            .lock()
            .rules
            .push(RuleSlot { rule, spent: false });
    }

    /// Records, for every later request, whether `needle` occurs in it, under
    /// `label`. The needle is never recorded, only the label.
    pub fn watch_marker(&self, label: impl Into<String>, needle: impl Into<String>) {
        self.shared
            .lock()
            .markers
            .push((label.into(), needle.into()));
    }

    pub fn records(&self) -> Vec<RequestRecord> {
        self.shared.lock().records.clone()
    }

    pub fn proxy_hits(&self) -> Vec<ProxyHit> {
        self.shared.lock().proxy_hits.clone()
    }

    /// Requests that wanted a model answer and no rule covered.
    pub fn unscripted(&self) -> Vec<RequestRecord> {
        self.records()
            .into_iter()
            .filter(RequestRecord::is_unscripted)
            .collect()
    }

    /// The unscripted requests as short lines (kind and size, no text), for a
    /// failure message that sits next to the screen.
    pub fn describe_unscripted(&self) -> String {
        let lines: Vec<String> = self
            .unscripted()
            .iter()
            .map(|r| {
                format!(
                    "  #{} {:?} {:?} {} bytes, {} tools, stream={}",
                    r.n,
                    r.api.expect("unscripted records are model requests"),
                    r.kind,
                    r.body_len,
                    r.tools.len(),
                    r.stream
                )
            })
            .collect();
        if lines.is_empty() {
            "no request went unscripted".to_string()
        } else {
            format!("requests no rule covered:\n{}", lines.join("\n"))
        }
    }

    /// Waits, up to `timeout`, until some request satisfies `pred`, and
    /// returns it. Not a sleep: it wakes as each request arrives.
    pub fn wait_for_request(
        &self,
        timeout: Duration,
        mut pred: impl FnMut(&RequestRecord) -> bool,
    ) -> Option<RequestRecord> {
        let deadline = Instant::now() + timeout;
        let mut inner = self.shared.lock();
        loop {
            if let Some(r) = inner.records.iter().find(|r| pred(r)) {
                return Some(r.clone());
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            inner = self
                .shared
                .changed
                .wait_timeout(inner, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        // A scenario that fails part-way never reaches the lines that print the
        // stand-in's side; the unwinding reaches this. Any guard the test thread
        // held was in a deeper frame, so it is gone by now.
        if std::thread::panicking() {
            eprintln!(
                "{}\nproxy hits: {:?}",
                self.describe_unscripted(),
                self.proxy_hits()
            );
        }
        self.shared.stop.store(true, Ordering::SeqCst);
        // `accept` blocks; a connection to each listener wakes it to see the flag.
        for port in [self.port, self.proxy_port] {
            let _ = TcpStream::connect_timeout(
                &SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
                Duration::from_secs(1),
            );
        }
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn spawn_acceptor(
    listener: TcpListener,
    shared: Arc<Shared>,
    serve: fn(TcpStream, &Shared),
) -> JoinHandle<()> {
    thread::spawn(move || {
        for conn in listener.incoming() {
            if shared.stop.load(Ordering::SeqCst) {
                return;
            }
            let Ok(stream) = conn else { continue };
            let shared = shared.clone();
            // Detached: a connection thread leaves within one idle poll of
            // the stop flag, and the process is ending anyway.
            thread::spawn(move || serve(stream, &shared));
        }
    })
}

// ---- the API listener ------------------------------------------------------

fn serve_api(stream: TcpStream, shared: &Shared) {
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_half);
    let mut stream = stream;
    while let Ok(Some(req)) = http::read_request(&mut reader, &shared.stop) {
        let close = req.wants_close();
        if answer_api(&mut stream, shared, &req, close).is_err() {
            return;
        }
        if close {
            http::close_gracefully(&stream);
            return;
        }
    }
}

fn route(req: &http::HttpRequest) -> Option<Api> {
    let path = req.path().trim_end_matches('/');
    if req.method != "POST" {
        None
    } else if path.ends_with("/v1/messages") {
        Some(Api::Messages)
    } else if path.ends_with("/responses") {
        Some(Api::Responses)
    } else if path.ends_with(":streamGenerateContent") || path.ends_with(":generateContent") {
        Some(Api::Gemini)
    } else {
        None
    }
}

/// What a Gemini request's URL says: `.../models/<model>:<method>?alt=sse`.
fn gemini_target(req: &http::HttpRequest) -> Target {
    let path = req.path();
    let method = path.rsplit_once(':').map_or("", |(_, method)| method);
    let model = path
        .rsplit_once("/models/")
        .and_then(|(_, rest)| rest.split_once(':'))
        .map(|(model, _)| model.to_string());
    Target {
        model,
        stream: method == "streamGenerateContent",
        sse: req.query().split('&').any(|pair| pair == "alt=sse"),
    }
}

fn gemini_wire(digest: &Digest) -> GeminiWire {
    match (digest.stream, digest.sse) {
        (true, true) => GeminiWire::Sse,
        (true, false) => GeminiWire::Array,
        (false, _) => GeminiWire::Single,
    }
}

fn answer_api(
    stream: &mut TcpStream,
    shared: &Shared,
    req: &http::HttpRequest,
    close: bool,
) -> io::Result<()> {
    let Some(api) = route(req) else {
        return answer_other(stream, shared, req, close);
    };
    let target = if api == Api::Gemini {
        gemini_target(req)
    } else {
        Target::default()
    };
    let digest = request::digest(api, &req.body, &target);

    let (reply, delay) = {
        let mut inner = shared.lock();
        let hit = inner
            .rules
            .iter()
            .position(|s| !s.spent && s.rule.when.matches(&digest));
        let picked = hit.map(|i| {
            let slot = &mut inner.rules[i];
            if slot.rule.once {
                slot.spent = true;
            }
            (i, slot.rule.reply.clone(), slot.rule.delay)
        });
        let n = inner.records.len() + 1;
        let (reply, rule, delay) = match picked {
            Some((i, r, d)) => (r, Some(i), d),
            None => (Reply::text(FALLBACK_TEXT), None, Duration::ZERO),
        };
        let marker_hits = |text: &str| -> Vec<String> {
            inner
                .markers
                .iter()
                .filter(|(_, needle)| text.contains(needle.as_str()))
                .map(|(label, _)| label.clone())
                .collect()
        };
        let record = RequestRecord {
            n,
            api: Some(api),
            method: req.method.clone(),
            path: req.path().to_string(),
            kind: digest.kind,
            body_len: req.body.len(),
            stream: digest.stream,
            model: digest.model.clone(),
            tools: digest.tools.clone(),
            declared: digest
                .declared
                .iter()
                .map(|d| (d.name.clone(), d.required.clone()))
                .collect(),
            parsed: digest.parsed,
            fresh_markers: marker_hits(&digest.fresh_text),
            any_markers: marker_hits(&digest.all_text),
            fresh_has_tool_result: digest.fresh_has_tool_result,
            rule,
            answered: if rule.is_some() {
                reply.label()
            } else {
                "fallback".to_string()
            },
        };
        inner.records.push(record);
        shared.changed.notify_all();
        (reply, delay)
    };

    if !delay.is_zero() {
        thread::sleep(delay);
    }
    let model = digest.model.as_deref().unwrap_or("stub-model");
    let (content_type, body) = match api {
        Api::Messages => reply::messages_body(&reply, model, digest.stream),
        Api::Responses => reply::responses_body(&reply, digest.stream),
        Api::Gemini => reply::gemini_body(&reply, model, gemini_wire(&digest), &digest.declared),
    };
    let extra: &[(&str, &str)] = match api {
        Api::Messages => &[("request-id", "req_stub"), ("Cache-Control", "no-cache")],
        Api::Responses | Api::Gemini => &[("Cache-Control", "no-cache")],
    };
    http::write_response(stream, 200, content_type, extra, &body, close)
}

/// A request that is not a model call: `count_tokens` gets a number, the Gemini
/// model list and token count their own answers, anything else a 404. Recorded either way, so a new endpoint an agent starts using
/// shows in the records.
fn answer_other(
    stream: &mut TcpStream,
    shared: &Shared,
    req: &http::HttpRequest,
    close: bool,
) -> io::Result<()> {
    let counting = req.method == "POST" && req.path().ends_with("/count_tokens");
    // agy lists the models it may use before it sends a prompt, and counts a
    // request's tokens through the Gemini API's own method.
    let gemini_counting = req.method == "POST" && req.path().ends_with(":countTokens");
    let gemini_models =
        req.method == "GET" && req.path().trim_end_matches('/').ends_with("/models");
    {
        let mut inner = shared.lock();
        let n = inner.records.len() + 1;
        inner.records.push(RequestRecord {
            n,
            api: None,
            method: req.method.clone(),
            path: req.path().to_string(),
            kind: RequestKind::Other,
            body_len: req.body.len(),
            stream: false,
            model: None,
            tools: Vec::new(),
            declared: Vec::new(),
            parsed: false,
            fresh_markers: Vec::new(),
            any_markers: Vec::new(),
            fresh_has_tool_result: false,
            rule: None,
            answered: if counting || gemini_counting {
                "count_tokens"
            } else if gemini_models {
                "models"
            } else {
                "404"
            }
            .to_string(),
        });
        shared.changed.notify_all();
    }
    if gemini_counting {
        http::write_response(
            stream,
            200,
            "application/json",
            &[],
            br#"{"totalTokens":5}"#,
            close,
        )
    } else if gemini_models {
        http::write_response(
            stream,
            200,
            "application/json",
            &[],
            GEMINI_MODELS.as_bytes(),
            close,
        )
    } else if counting {
        http::write_response(
            stream,
            200,
            "application/json",
            &[],
            br#"{"input_tokens":100}"#,
            close,
        )
    } else {
        http::write_response(
            stream,
            404,
            "application/json",
            &[],
            br#"{"type":"error","error":{"type":"not_found_error","message":"stub: no such route"}}"#,
            close,
        )
    }
}

/// The one model the stand-in lists. What agy picks does not depend on it: the
/// model it asks for is the one in its own settings.
const GEMINI_MODELS: &str = r#"{"models":[{"name":"models/stub-model","supportedGenerationMethods":["generateContent","streamGenerateContent","countTokens"]}]}"#;

// ---- the refusing proxy ----------------------------------------------------

fn serve_proxy(stream: TcpStream, shared: &Shared) {
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_half);
    let mut stream = stream;
    if let Ok(Some(req)) = http::read_request(&mut reader, &shared.stop) {
        {
            let mut inner = shared.lock();
            // A plain-HTTP request names its whole URL; keep the authority,
            // which says where it was headed, and drop the path and query.
            let target = req
                .target
                .strip_prefix("http://")
                .map_or(req.target.as_str(), |rest| {
                    rest.split('/').next().unwrap_or(rest)
                })
                .to_string();
            inner.proxy_hits.push(ProxyHit {
                method: req.method.clone(),
                target,
            });
            shared.changed.notify_all();
        }
        let _ = http::write_response(
            &mut stream,
            502,
            "text/plain",
            &[],
            b"refused by the e2e stub",
            true,
        );
    }
}
