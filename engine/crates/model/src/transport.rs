//! HTTP to one provider. One request, one answer: nothing is retried, redirected, cached, proxied
//! (unless the caller names a proxy) or decompressed. HTTP/1.1, so that dropping an answer closes its
//! connection and the provider can stop.

use std::{
    collections::VecDeque,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    pin::Pin,
    sync::Arc,
    time::Duration,
};

use reqwest::{
    Response, Url,
    header::{self, HeaderMap, HeaderValue},
    redirect,
};
use serde::Deserialize;
use serde_json::value::RawValue;

use crate::{
    about::{self, About},
    codec::{self, Decoder, EncodeError, Frames, Lost},
    error::{self, Class, Error, Retry},
    profile::{Listing, Profile},
    secret::{Credential, Endpoint, Secret, SetupError},
    types::*,
};

/// Longest event of a stream.
const EVENT: usize = 8 * 1024 * 1024;
/// Most of an error's body that is read.
const ERROR_BODY: usize = 64 * 1024;
/// Longest list of models.
const LIST: usize = 4 * 1024 * 1024;
const MODELS: usize = 10_000;
/// Most pages of it, and how many models are asked for in each: as many as are given.
const PAGES: usize = 10;
const PAGE: &str = "1000";
/// How long a finished answer may take to let go of its connection, which can then be used again.
const DRAIN: Duration = Duration::from_millis(100);

#[derive(Debug, Clone)]
pub struct Options {
    /// Name, connection and TLS.
    pub connect: Duration,
    /// All of it to the answer's head. A model may be loaded or a long prompt read in this time.
    pub first_byte: Duration,
    /// Between one piece of the answer and the next.
    pub idle: Duration,
    /// For https only. The environment's proxies are never used.
    pub proxy: Option<String>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(15),
            first_byte: Duration::from_secs(600),
            idle: Duration::from_secs(300),
            proxy: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CallError {
    /// Nothing was sent.
    #[error(transparent)]
    Encode(#[from] EncodeError),
    #[error(transparent)]
    Provider(#[from] Error),
}

/// What has a credential that does not last: asked before each request, it gives one that is good now.
pub trait Renew: Send + Sync {
    fn now(&self) -> Pin<Box<dyn Future<Output = Result<Arc<Credential>, Error>> + Send + '_>>;
}

#[derive(Clone)]
enum Source {
    None,
    Fixed(Arc<Credential>),
    Renewed(Arc<dyn Renew>),
}
impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Source::None => f.write_str("None"),
            Source::Fixed(c) => c.fmt(f),
            Source::Renewed(_) => f.write_str("Renewed"),
        }
    }
}

/// One connection: a provider, where it is, and the credential for it.
#[derive(Debug, Clone)]
pub struct Client {
    http: reqwest::Client,
    endpoint: Endpoint,
    source: Source,
    profile: Arc<Profile>,
    headers: HeaderMap,
    options: Options,
}

impl Client {
    pub fn new(
        profile: Profile,
        endpoint: Endpoint,
        credential: Option<Credential>,
        options: Options,
    ) -> Result<Self, SetupError> {
        if let Some(c) = &credential
            && c.origin() != endpoint.origin()
        {
            return Err(SetupError::OtherOrigin {
                made_for: c.origin().clone(),
                used_at: endpoint.origin().clone(),
            });
        }
        let http = build(&endpoint, &options)?;
        let headers = profile.checked_headers()?;
        let source = credential.map_or(Source::None, |c| Source::Fixed(Arc::new(c)));
        Ok(Self { http, endpoint, source, profile: Arc::new(profile), headers, options })
    }

    /// With a credential that is renewed. What it gives is sent to its own origin only, as any is.
    pub fn renewed(
        profile: Profile,
        endpoint: Endpoint,
        source: Arc<dyn Renew>,
        options: Options,
    ) -> Result<Self, SetupError> {
        let c = Self::new(profile, endpoint, None, options)?;
        Ok(Self { source: Source::Renewed(source), ..c })
    }

    async fn credential(&self) -> Result<Option<Arc<Credential>>, Error> {
        match &self.source {
            Source::None => Ok(None),
            Source::Fixed(c) => Ok(Some(c.clone())),
            Source::Renewed(r) => r.now().await.map(Some),
        }
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    /// Sends the request and returns its answer once it has begun. Dropping this future, or the
    /// answer, closes the connection.
    pub async fn stream(&self, request: &Request) -> Result<Answer, CallError> {
        let path = codec::path(self.profile.codec, &request.model)?;
        let encoded = codec::encode(request, &self.profile)?;
        let credential = self.credential().await.map_err(|e| e.sealed(None))?;
        let answer = self
            .post(&path, encoded.body, credential.as_ref())
            .await
            .map_err(|e| sealed(e, credential.as_ref()))?;
        let quirks = self.profile.quirks(&request.model);
        Ok(Answer {
            request_id: request_id(answer.headers(), credential.as_ref().map(|c| c.secret())),
            response: Some(answer),
            frames: Frames::new(self.profile.codec, EVENT),
            decoder: Decoder::new(self.profile.codec, &quirks),
            scope: codec::scope(request, &self.profile),
            ready: VecDeque::new(),
            failed: None,
            idle: self.options.idle,
            credential,
            lost: encoded.lost,
        })
    }

    /// What the server has: all of it, or an error. OpenAI's list, and that of any server that speaks
    /// its protocols, is one answer; Gemini's comes in pages.
    pub async fn list_models(&self) -> Result<Vec<ModelInfo>, CallError> {
        // Bedrock's is at another origin than its models, where no credential for these goes (SI-4).
        if self.profile.codec == Codec::Converse {
            return Err(EncodeError::Unsupported("the list of models").into());
        }
        let credential = self.credential().await.map_err(|e| e.sealed(None))?;
        let c = credential.as_ref();
        let list = match (self.profile.codec, self.profile.listing) {
            (_, Listing::Slugs) => self.slugs(c).await,
            (_, Listing::Capabilities) => self.capable(c).await,
            (Codec::Gemini, _) => self.pages(c).await,
            _ => self.list(c).await,
        };
        Ok(list.map_err(|e| sealed(e, c))?)
    }

    /// Those that are to be offered, in the server's order.
    async fn slugs(&self, c: Option<&Arc<Credential>>) -> Result<Vec<ModelInfo>, Error> {
        #[derive(Deserialize)]
        struct List {
            models: Vec<Box<RawValue>>,
        }
        #[derive(Deserialize)]
        struct Named {
            slug: String,
            display_name: Option<String>,
            visibility: Option<String>,
        }
        let url = self.endpoint.at("models").map_err(setup)?;
        let page = self.page(&url, LIST, c).await?;
        let list: List = page.read()?;
        if list.models.len() > MODELS {
            return Err(too_many_models());
        }
        let mut models = Vec::new();
        for raw in list.models {
            let m: Named = page.model(&raw)?;
            if m.visibility.as_deref() == Some("list") {
                let native = Json::from(&*raw);
                let about = about::chatgpt(&native.value());
                models.push(ModelInfo { id: m.slug, name: m.display_name, about, native });
            }
        }
        Ok(models)
    }

    /// Anthropic's, as long as there are more (platform.claude.com/docs/en/api/models/list, read
    /// 2026-11-26).
    async fn capable(&self, c: Option<&Arc<Credential>>) -> Result<Vec<ModelInfo>, Error> {
        #[derive(Deserialize)]
        struct List {
            data: Vec<Box<RawValue>>,
            #[serde(default)]
            has_more: bool,
            last_id: Option<String>,
        }
        #[derive(Deserialize)]
        struct Named {
            id: String,
            display_name: Option<String>,
        }
        let first = self.endpoint.at("models").map_err(setup)?;
        let (mut models, mut after, mut room) = (Vec::new(), None::<String>, LIST);
        for _ in 0..PAGES {
            let mut url = first.clone();
            url.query_pairs_mut().append_pair("limit", PAGE);
            if let Some(id) = &after {
                url.query_pairs_mut().append_pair("after_id", id);
            }
            let page = self.page(&url, room, c).await?;
            room -= page.body.len();
            let list: List = page.read()?;
            if models.len() + list.data.len() > MODELS {
                return Err(too_many_models());
            }
            for raw in list.data {
                let m: Named = page.model(&raw)?;
                let native = Json::from(&*raw);
                let about = about::anthropic(&native.value());
                models.push(ModelInfo { id: m.id, name: m.display_name, about, native });
            }
            after = list.last_id.filter(|_| list.has_more);
            if after.is_none() {
                return Ok(models);
            }
        }
        Err(Error::protocol(format!("the list of models has more than {PAGES} pages")))
    }

    async fn list(&self, c: Option<&Arc<Credential>>) -> Result<Vec<ModelInfo>, Error> {
        #[derive(Deserialize)]
        struct List {
            data: Vec<Box<RawValue>>,
        }
        #[derive(Deserialize)]
        struct Named {
            id: String,
            name: Option<serde_json::Value>,
        }
        let url = self.endpoint.at("models").map_err(setup)?;
        let page = self.page(&url, LIST, c).await?;
        let list: List = page.read()?;
        if list.data.len() > MODELS {
            return Err(too_many_models());
        }
        let mut models = Vec::with_capacity(list.data.len());
        for raw in list.data {
            let Named { id, name } = page.model(&raw)?;
            let native = Json::from(&*raw);
            // Where a name and what else there is to it are known to be.
            let (name, about) = match self.profile.listing {
                Listing::Reasoning => (
                    name.and_then(|n| n.as_str().map(str::to_owned)),
                    about::openrouter(&native.value()),
                ),
                _ => (None, About::default()),
            };
            models.push(ModelInfo { id, name, about, native });
        }
        Ok(models)
    }

    /// Gemini's, of the models that can be asked as this crate asks (api-reference/models).
    async fn pages(&self, c: Option<&Arc<Credential>>) -> Result<Vec<ModelInfo>, Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct List {
            #[serde(default)]
            models: Vec<Box<RawValue>>,
            next_page_token: Option<String>,
            /// A page without models and an error look alike else.
            error: Option<serde::de::IgnoredAny>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Named {
            name: String,
            supported_generation_methods: Option<Vec<String>>,
        }
        let first = self.endpoint.at("models").map_err(setup)?;
        let (mut models, mut token, mut room, mut seen) = (Vec::new(), None::<String>, LIST, 0);
        for _ in 0..PAGES {
            let mut url = first.clone();
            url.query_pairs_mut().append_pair("pageSize", PAGE);
            if let Some(token) = &token {
                url.query_pairs_mut().append_pair("pageToken", token);
            }
            let page = self.page(&url, room, c).await?;
            room -= page.body.len();
            let list: List = page.read()?;
            if list.error.is_some() {
                return Err(page.error());
            }
            seen += list.models.len();
            if seen > MODELS {
                return Err(too_many_models());
            }
            for raw in list.models {
                let named: Named = page.model(&raw)?;
                let asked = |methods: Vec<String>| methods.iter().any(|m| m == "generateContent");
                if named.supported_generation_methods.is_none_or(asked) {
                    let id = named.name.strip_prefix("models/").unwrap_or(&named.name).to_owned();
                    let native = Json::from(&*raw);
                    let about = about::gemini(&id, &native.value());
                    models.push(ModelInfo { id, name: None, about, native });
                }
            }
            token = list.next_page_token.filter(|t| !t.is_empty());
            if token.is_none() {
                return Ok(models);
            }
        }
        Err(Error::protocol(format!("the list of models has more than {PAGES} pages")))
    }

    async fn page(
        &self,
        url: &Url,
        room: usize,
        c: Option<&Arc<Credential>>,
    ) -> Result<Page, Error> {
        let request = self.request(self.http.get(url.clone()), url, "application/json", c)?;
        let mut answer = self.send(request).await?;
        let body = read(&mut answer, room, self.options.idle).await?;
        if body.len() > room {
            return Err(Error::protocol(format!("the list of models is larger than {LIST} bytes")));
        }
        Ok(Page { body, head: answer.headers().clone() })
    }

    async fn post(
        &self,
        path: &str,
        body: Vec<u8>,
        c: Option<&Arc<Credential>>,
    ) -> Result<Response, Error> {
        let url = self.endpoint.at(path).map_err(setup)?;
        let stream = codec::media_type(self.profile.codec);
        let request = self
            .request(self.http.post(url.clone()), &url, stream, c)?
            .header(header::CONTENT_TYPE, "application/json")
            .body(body);
        let mut answer = self.send(request).await?;
        let kind = answer.headers().get(header::CONTENT_TYPE);
        let kind = kind.and_then(|v| v.to_str().ok()).unwrap_or("").trim().to_ascii_lowercase();
        if kind.is_empty() || kind.starts_with(stream) {
            return Ok(answer);
        }
        // Not a stream although it succeeded. It may still say what went wrong.
        let status = answer.status().as_u16();
        let body = text(&read(&mut answer, ERROR_BODY, self.options.idle).await?);
        Err(if error::is_error(&body) {
            let mut e = Error::provider(None, &body);
            e.status = Some(status);
            with_head(e, answer.headers())
        } else {
            let what = if kind.starts_with("text/html") { "a web page" } else { "something else" };
            Error::protocol(format!("the answer is not a stream but {what}"))
        })
    }

    fn request(
        &self,
        request: reqwest::RequestBuilder,
        url: &Url,
        accept: &'static str,
        credential: Option<&Arc<Credential>>,
    ) -> Result<reqwest::RequestBuilder, Error> {
        let mut request = request
            .headers(self.headers.clone())
            .header(header::ACCEPT, HeaderValue::from_static(accept));
        if let Some(credential) = credential {
            let (name, value) = credential.header(url).map_err(setup)?;
            request = request.header(name, value);
        }
        Ok(request)
    }

    /// The answer's head, if it is one of success.
    async fn send(&self, request: reqwest::RequestBuilder) -> Result<Response, Error> {
        let limit = self.options.first_byte;
        let mut answer = match tokio::time::timeout(limit, request.send()).await {
            Err(_) => return Err(timeout(Class::Network, "the provider did not answer", limit)),
            Ok(Err(e)) => return Err(not_sent(&e, &self.options)),
            Ok(Ok(answer)) => answer,
        };
        let status = answer.status();
        if status.is_redirection() {
            return Err(Error {
                status: Some(status.as_u16()),
                ..Error::protocol("the provider answered with a redirect, which is never followed")
            });
        }
        if answer.headers().get(header::CONTENT_ENCODING).is_some_and(|e| e != "identity") {
            return Err(Error::protocol("the answer is compressed, which was not asked for"));
        }
        if status.is_success() {
            return Ok(answer);
        }
        // What can be had of it: the status alone already says what to do.
        let body = read(&mut answer, ERROR_BODY, self.options.idle).await.unwrap_or_default();
        // Amazon's name of an error is in the head
        // (smithy.io/2.0/aws/protocols/aws-restjson1-protocol.html#operation-error-serialization).
        let name = answer.headers().get("x-amzn-errortype").and_then(|v| v.to_str().ok());
        Err(with_head(Error::named(Some(status.as_u16()), name, &text(&body)), answer.headers()))
    }
}

fn sealed(e: Error, c: Option<&Arc<Credential>>) -> Error {
    e.sealed(c.map(|c| c.secret()))
}

/// Of a list of models.
struct Page {
    body: Vec<u8>,
    head: HeaderMap,
}
impl Page {
    fn read<'a, T: Deserialize<'a>>(&'a self) -> Result<T, Error> {
        serde_json::from_slice(&self.body).map_err(|e| self.odd(&e))
    }
    fn model<'a, T: Deserialize<'a>>(&self, raw: &'a RawValue) -> Result<T, Error> {
        serde_json::from_str(raw.get()).map_err(|e| self.odd(&e))
    }
    /// Some servers answer an address they do not have with success and an error.
    fn odd(&self, e: &serde_json::Error) -> Error {
        match error::is_error(&text(&self.body)) {
            true => self.error(),
            false => Error::protocol(format!("the list of models cannot be read: {e}")),
        }
    }
    fn error(&self) -> Error {
        with_head(Error::provider(None, &text(&self.body)), &self.head)
    }
}

fn too_many_models() -> Error {
    Error::protocol(format!("the server lists more than {MODELS} models"))
}

/// A model a server has, and all it says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    /// For people, where the list has one beside the id.
    pub name: Option<String>,
    pub about: About,
    pub native: Json,
}

impl ModelInfo {
    /// One of which nothing else has been said.
    pub fn named(id: String) -> Self {
        Self { id, name: None, about: About::default(), native: serde_json::Value::Null.into() }
    }
}

/// An answer on its way.
pub struct Answer {
    response: Option<Response>,
    frames: Frames,
    decoder: Decoder,
    scope: Scope,
    /// Of the last piece that came.
    ready: VecDeque<Event>,
    failed: Option<Error>,
    idle: Duration,
    credential: Option<Arc<Credential>>,
    request_id: Option<String>,
    lost: Vec<Lost>,
}

impl std::fmt::Debug for Answer {
    /// Without the head: a server can put anything in it, also what it was sent.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Answer").field("scope", &self.scope).finish_non_exhaustive()
    }
}

impl Answer {
    /// What the provider's support would ask for.
    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }
    /// What of the history was not sent.
    pub fn lost(&self) -> &[Lost] {
        &self.lost
    }
    /// For an [`crate::Accumulator`].
    pub fn scope(&self) -> &Scope {
        &self.scope
    }
    /// `text` without the secret the request was sent with, also as JSON would write it: a server
    /// can put anything in what it answers.
    pub fn sealed(&self, text: &str) -> String {
        match &self.credential {
            Some(c) => c.secret().strip(text),
            None => text.to_owned(),
        }
    }

    /// The next event. After an error, or after [`Event::End`], there is none. A call that is
    /// dropped before it returns loses nothing.
    pub async fn next(&mut self) -> Option<Result<Event, Error>> {
        loop {
            if let Some(event) = self.ready.pop_front() {
                return Some(Ok(event));
            }
            if let Some(e) = self.failed.take() {
                self.response = None;
                let secret = self.credential.as_ref().map(|c| c.secret());
                let mut e = e.sealed(secret);
                e.request_id = e.request_id.or_else(|| self.request_id.clone());
                return Some(Err(e));
            }
            let response = self.response.as_mut()?;
            if self.decoder.ended() {
                // All that is left is the end of the body.
                let _ = tokio::time::timeout(DRAIN, response.chunk()).await;
                self.response = None;
                return None;
            }
            let chunk = tokio::time::timeout(self.idle, response.chunk()).await;
            self.take(chunk);
        }
    }

    fn take<B: AsRef<[u8]>, E>(&mut self, chunk: Result<reqwest::Result<Option<B>>, E>) {
        let mut out = Vec::new();
        let done = match chunk {
            Ok(Ok(Some(bytes))) => {
                let mut events = Vec::new();
                let read = self.frames.push(bytes.as_ref(), &mut events);
                events.iter().try_for_each(|e| self.decoder.event(e, &mut out)).and_then(|()| {
                    match read {
                        Err(_) if self.decoder.ended() => Ok(()),
                        read => read,
                    }
                })
            }
            Ok(Ok(None)) => self.decoder.finish(&mut out),
            Ok(Err(e)) => self.decoder.finish(&mut out).map_err(|_| {
                Error::cut_short(format!("the connection was lost: {}", innermost(&e)))
            }),
            Err(_) => self
                .decoder
                .finish(&mut out)
                .map_err(|_| timeout(Class::CutShort, "nothing more came", self.idle)),
        };
        self.failed = done.err();
        self.ready.extend(out);
    }
}

pub(crate) fn build(endpoint: &Endpoint, options: &Options) -> Result<reqwest::Client, SetupError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| SetupError::Http(e.to_string()))?
        .dangerous() // The system's own verifier is set by this door; there is no other.
        .with_custom_certificate_verifier(Arc::new(
            rustls_platform_verifier::Verifier::new(provider)
                .map_err(|e| SetupError::Http(e.to_string()))?,
        ))
        .with_no_client_auth();
    let mut builder = reqwest::Client::builder()
        .user_agent(concat!("axiom/", env!("CARGO_PKG_VERSION")))
        .tls_backend_preconfigured(tls)
        .redirect(redirect::Policy::none())
        .retry(reqwest::retry::never())
        .referer(false)
        .http1_only()
        .no_proxy()
        .connect_timeout(options.connect)
        .pool_idle_timeout(Duration::from_secs(30));
    if endpoint.is_plain() {
        // Whatever a resolver says of `localhost`, it is this machine.
        let (host, port) = endpoint.host();
        let here =
            [(IpAddr::V4(Ipv4Addr::LOCALHOST), port), (IpAddr::V6(Ipv6Addr::LOCALHOST), port)];
        builder = builder.resolve_to_addrs(host, &here.map(SocketAddr::from));
    }
    if let Some(proxy) = &options.proxy {
        let url = Url::parse(proxy).map_err(|_| SetupError::BadProxy)?;
        let named = !url.username().is_empty() || url.password().is_some();
        if endpoint.is_plain() || named || !["http", "https"].contains(&url.scheme()) {
            return Err(SetupError::BadProxy);
        }
        let proxy = reqwest::Proxy::https(url).map_err(|_| SetupError::BadProxy)?;
        builder = builder.proxy(proxy);
    }
    builder.build().map_err(|e| SetupError::Http(innermost(&e)))
}

/// At most one byte more than `most`, so that too much can be told from enough.
async fn read(answer: &mut Response, most: usize, idle: Duration) -> Result<Vec<u8>, Error> {
    let mut body = Vec::new();
    while body.len() <= most {
        match tokio::time::timeout(idle, answer.chunk()).await {
            Ok(Ok(Some(bytes))) => {
                let room = most + 1 - body.len();
                body.extend_from_slice(&bytes[..bytes.len().min(room)]);
            }
            Ok(Ok(None)) => break,
            Ok(Err(e)) => {
                let what = format!("the connection was lost: {}", innermost(&e));
                return Err(Error::cut_short(what));
            }
            Err(_) => return Err(timeout(Class::CutShort, "nothing more came", idle)),
        }
    }
    Ok(body)
}

fn text(body: &[u8]) -> String {
    String::from_utf8_lossy(body).into_owned()
}

fn with_head(mut e: Error, head: &HeaderMap) -> Error {
    let get = |name: &str| head.get(name).and_then(|v| v.to_str().ok());
    e.request_id = ["request-id", "x-request-id", "x-amzn-requestid"]
        .into_iter()
        .find_map(get)
        .map(str::to_owned)
        .or(e.request_id);
    e.retry_after = get("retry-after").and_then(|v| error::retry_after(v, now()));
    e
}

fn request_id(head: &HeaderMap, secret: Option<&Secret>) -> Option<String> {
    with_head(Error::protocol(""), head).sealed(secret).request_id
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn setup(e: SetupError) -> Error {
    Error::new(Class::BadRequest, Retry::Never, e.to_string())
}

fn timeout(class: Class, what: &str, after: Duration) -> Error {
    Error::new(class, Retry::Restart, format!("{what} for {} s", after.as_secs_f32()))
}

/// The request did not get an answer.
fn not_sent(e: &reqwest::Error, options: &Options) -> Error {
    if e.is_connect() && e.is_timeout() {
        let what = "no connection to the provider";
        return Error { retry: Retry::Safe, ..timeout(Class::Network, what, options.connect) };
    }
    if e.is_connect() {
        let what = format!("no connection to the provider: {}", innermost(e));
        return Error::new(Class::Network, Retry::Safe, what);
    }
    if e.is_builder() {
        return Error::new(Class::BadRequest, Retry::Never, "the request cannot be made");
    }
    let what = format!("the connection was lost before an answer: {}", innermost(e));
    Error::new(Class::Network, Retry::Restart, what)
}

/// What went wrong at the bottom. The layers above add the address and say "error" again.
pub(crate) fn innermost(e: &dyn std::error::Error) -> String {
    let mut e = e;
    while let Some(source) = e.source() {
        e = source;
    }
    e.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::Auth;

    #[tokio::test]
    async fn a_plain_address_is_this_machine_whatever_a_resolver_says() {
        let here = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        // A name no resolver knows (RFC 6761), as an endpoint never has it.
        let url = format!("http://nobody.invalid:{}/v1", here.local_addr().unwrap().port());
        let (reached, was_reached) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while let Ok((socket, _)) = here.accept() {
                drop(socket);
                let _ = reached.send(());
            }
        });
        let profile = Profile::openai_compatible("p", "");
        let options = Options::default();
        let client = Client::new(profile, Endpoint::unchecked(&url), None, options).unwrap();
        // It is reached, and hangs up.
        assert_eq!(client.list(None).await.unwrap_err().class, Class::Network);
        was_reached.recv_timeout(Duration::from_secs(10)).unwrap();
    }

    /// None of reqwest's own words reach an error unread, but they are kept clean all the same.
    #[tokio::test]
    async fn the_http_client_does_not_print_the_credential() {
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let rude = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let polite = rude.local_addr().unwrap();
        std::thread::spawn(move || while rude.accept().is_ok() {});
        for url in [format!("http://{closed}/v1"), format!("http://{polite}/v1")] {
            let endpoint = Endpoint::parse(&url).unwrap();
            let secret = Secret::new("sk-canary".into());
            let credential = Credential::new(endpoint.origin(), &Auth::Bearer, secret).unwrap();
            let profile = Profile::openai_compatible("p", &url);
            let client =
                Client::new(profile, endpoint, Some(credential), Options::default()).unwrap();
            let url = client.endpoint.at("models").unwrap();
            let request = {
                let c = client.credential().await.unwrap();
                client.request(client.http.get(url.clone()), &url, "x", c.as_ref()).unwrap()
            };
            let mut shown = format!("{request:?} {client:?}");
            let request = request.build().unwrap();
            shown += &format!("{request:?}");
            assert!(request.headers()[header::AUTHORIZATION] == "Bearer sk-canary");
            let e = client.http.execute(request).await.unwrap_err();
            shown += &format!("{e} {e:?} {e:#?}");
            let mut source = std::error::Error::source(&e);
            while let Some(s) = source {
                shown += &format!("{s} {s:?}");
                source = s.source();
            }
            assert!(!shown.contains("canary"), "{shown}");
        }
    }
}
