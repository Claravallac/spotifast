//! Jam: listening together with friends.
//!
//! A Jam is Spotify's shared session. The host starts one, anyone with its
//! link joins, and the people in it control what plays. There is no Web API
//! for it; the streaming session speaks the same `social-connect` requests
//! Spotify's own apps do, and the dealer tells it when the group changes.
//!
//! The engine hands its session over in [`attach`] each time it connects.
//! Requests run on that session's runtime and leave their answer in a shared
//! view the window reads, so nothing here touches the app's own state.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use futures_util::StreamExt as _;
use librespot_core::dealer::protocol::{Message, PayloadValue};
use librespot_core::{Error, Session, error::ErrorKind};
use librespot_protocol::social_connect_v2::{Session as SocialSession, SessionType};
use protobuf::Message as _;
use reqwest::Method;
use reqwest::header::{CONTENT_LENGTH, HeaderMap, HeaderValue};

const INFO: &str = "/social-connect/v2/sessions/info";
const JOIN: &str = "/social-connect/v2/sessions/join";
const CURRENT: &str = "/social-connect/v2/sessions/current";
const START: &str = "/social-connect/v2/sessions/current_or_new";
const SESSIONS: &str = "/social-connect/v3/sessions";
const TOPIC: &str = "social-connect/v2/session_update";
const INVITE: &str = "https://open.spotify.com/socialsession/";

/// One person in a Jam.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub image: Option<String>,
    /// They started the Jam.
    pub host: bool,
    /// It is this account.
    pub you: bool,
}

/// A Jam this account is in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Jam {
    pub members: Vec<Member>,
    /// This account started it.
    pub owner: bool,
    /// The link that invites others. Only the host has it.
    pub link: Option<String>,
}

/// What the window shows.
#[derive(Clone, Debug, Default)]
pub struct View {
    /// The Jam this account is in, if any.
    pub jam: Option<Jam>,
    /// A request is on its way.
    pub busy: bool,
    /// Why the last request failed.
    pub error: Option<String>,
}

/// Whether the Jam window is open.
pub static OPEN: AtomicBool = AtomicBool::new(false);

struct Engine {
    session: Session,
    runtime: tokio::runtime::Handle,
}

static ENGINE: Mutex<Option<Arc<Engine>>> = Mutex::new(None);
static VIEW: Mutex<View> = Mutex::new(View {
    jam: None,
    busy: false,
    error: None,
});
static REPAINT: Mutex<Option<egui::Context>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What the window shows now.
pub fn view() -> View {
    lock(&VIEW).clone()
}

/// Lets the requests wake the window when they finish.
pub fn set_repaint(ctx: &egui::Context) {
    let mut slot = lock(&REPAINT);
    if slot.is_none() {
        *slot = Some(ctx.clone());
    }
}

fn wake() {
    if let Some(ctx) = lock(&REPAINT).as_ref() {
        ctx.request_repaint();
    }
}

fn update(change: impl FnOnce(&mut View)) {
    change(&mut lock(&VIEW));
    wake();
}

/// Takes the session of a new engine, and follows the Jam updates its dealer
/// sends. Called from the engine's runtime, before its Spirc starts the
/// dealer, while the dealer still takes subscriptions.
pub fn attach(session: &Session) {
    let runtime = match tokio::runtime::Handle::try_current() {
        Ok(runtime) => runtime,
        Err(_) => return,
    };
    *lock(&ENGINE) = Some(Arc::new(Engine {
        session: session.clone(),
        runtime,
    }));
    match session.dealer().listen_for(TOPIC, Ok) {
        Ok(mut updates) => {
            let own = session.username();
            tokio::spawn(async move {
                while let Some(message) = updates.next().await {
                    let Ok(message) = message else { continue };
                    match change_in(&message, &own) {
                        Change::Ended => update(|view| view.jam = None),
                        Change::Now(jam) => update(|view| {
                            view.jam = Some(jam);
                            view.error = None;
                        }),
                        Change::Nothing => {}
                    }
                }
            });
        }
        Err(error) => log::warn!("jam updates unavailable: {error}"),
    }
}

fn engine() -> Result<Arc<Engine>, String> {
    lock(&ENGINE)
        .clone()
        .ok_or_else(|| "Spotifast is not connected to Spotify yet".to_owned())
}

/// Runs a request on the engine's runtime and shows what it answers.
fn run<F>(job: impl FnOnce(Session) -> F + Send + 'static)
where
    F: std::future::Future<Output = Result<Option<Jam>, Error>> + Send + 'static,
{
    let engine = match engine() {
        Ok(engine) => engine,
        Err(error) => {
            update(|view| view.error = Some(error));
            return;
        }
    };
    if lock(&VIEW).busy {
        return;
    }
    update(|view| {
        view.busy = true;
        view.error = None;
    });
    let session = engine.session.clone();
    engine.runtime.spawn(async move {
        let answer = job(session).await;
        update(|view| {
            view.busy = false;
            match answer {
                Ok(jam) => view.jam = jam,
                Err(error) => {
                    log::warn!("jam: {error}");
                    view.error = Some(error.to_string());
                }
            }
        });
    });
}

/// Starts a Jam, or takes the one already running.
pub fn start() {
    run(|session| async move { begin(&session).await.map(Some) });
}

/// Joins the Jam a link invites to.
pub fn join(link: &str) {
    let Some(token) = token_in(link.trim()) else {
        update(|view| view.error = Some("That is not a Jam link".to_owned()));
        return;
    };
    run(move |session| async move { enter(&session, &token).await.map(Some) });
}

/// Leaves the Jam; the host ends it for everyone.
pub fn leave() {
    run(|session| async move {
        end(&session).await?;
        Ok(None)
    });
}

/// Asks Spotify which Jam this account is in.
pub fn refresh() {
    run(|session| async move { now(&session).await });
}

/// Removes a member. The host only.
pub fn kick(member: String) {
    run(|session| async move {
        remove(&session, &member).await?;
        now(&session).await
    });
}

fn headers(session: &Session, post: bool) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if post {
        headers.insert(CONTENT_LENGTH, HeaderValue::from_static("0"));
    }
    if let Ok(id) = HeaderValue::from_str(&session.connection_id())
        && !id.is_empty()
    {
        headers.insert("spotify-connection-id", id);
    }
    headers
}

/// Whether `id` is safe to put in a URL path.
fn is_path_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

async fn begin(session: &Session) -> Result<Jam, Error> {
    let endpoint = format!(
        "{START}?activate=true&local_device_id={}&type=REMOTE",
        session.device_id()
    );
    let body = session
        .spclient()
        .request(&Method::GET, &endpoint, Some(headers(session, false)), None)
        .await
        .map_err(|e| Error::new(e.kind, format!("cannot start a Jam: {e}")))?;
    read(&body, &session.username())
        .map(|read| read.jam)
        .ok_or_else(|| Error::data_loss("the Jam that started cannot be read"))
}

async fn enter(session: &Session, token: &str) -> Result<Jam, Error> {
    if !is_path_id(token) {
        return Err(Error::invalid_argument("invalid Jam invitation"));
    }
    let endpoint = format!(
        "{JOIN}/{token}?playback_control=LISTEN_AND_CONTROL&join_type=deeplinking&local_device_id={}",
        session.device_id()
    );
    let body = session
        .spclient()
        .request(&Method::POST, &endpoint, Some(headers(session, true)), None)
        .await
        .map_err(|e| Error::new(e.kind, format!("cannot join the Jam: {e}")))?;
    read(&body, &session.username())
        .map(|read| read.jam)
        .ok_or_else(|| Error::data_loss("the Jam you were invited to cannot be read"))
}

async fn current(session: &Session) -> Result<Option<Read>, Error> {
    let answer = session
        .spclient()
        .request(&Method::GET, CURRENT, Some(headers(session, false)), None)
        .await;
    match answer {
        Ok(body) => {
            let read = read(&body, &session.username())
                .ok_or_else(|| Error::data_loss("the Jam answer cannot be read"))?;
            // Spotify keeps a solo session for plain playback; it is no Jam.
            Ok((!read.background).then_some(read))
        }
        Err(error) if error.kind == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::new(
            error.kind,
            format!("cannot read the Jam: {error}"),
        )),
    }
}

async fn now(session: &Session) -> Result<Option<Jam>, Error> {
    Ok(current(session).await?.map(|read| read.jam))
}

async fn end(session: &Session) -> Result<(), Error> {
    let Some(read) = current(session).await? else {
        return Ok(());
    };
    if !is_path_id(&read.id) {
        return Err(Error::data_loss("the Jam has an invalid id"));
    }
    let (method, suffix) = if read.jam.owner {
        (Method::DELETE, "")
    } else {
        (Method::POST, "/leave")
    };
    let endpoint = format!(
        "{SESSIONS}/{}{suffix}?local_device_id={}",
        read.id,
        session.device_id()
    );
    let post = method == Method::POST;
    session
        .spclient()
        .request(&method, &endpoint, Some(headers(session, post)), None)
        .await
        .map_err(|e| Error::new(e.kind, format!("cannot leave the Jam: {e}")))?;
    Ok(())
}

async fn remove(session: &Session, member: &str) -> Result<(), Error> {
    let Some(read) = current(session).await? else {
        return Ok(());
    };
    if !is_path_id(&read.id) || !is_path_id(member) {
        return Err(Error::invalid_argument("invalid Jam member"));
    }
    let endpoint = format!(
        "{SESSIONS}/{}/member/{member}/kick?local_device_id={}",
        read.id,
        session.device_id()
    );
    session
        .spclient()
        .request(&Method::POST, &endpoint, Some(headers(session, true)), None)
        .await
        .map_err(|e| Error::new(e.kind, format!("cannot remove {member}: {e}")))?;
    Ok(())
}

/// What a dealer message says about the Jam.
#[derive(Debug, PartialEq, Eq)]
enum Change {
    Ended,
    Now(Jam),
    Nothing,
}

fn change_in(message: &Message, own: &str) -> Change {
    let PayloadValue::Json(json) = &message.payload else {
        return Change::Nothing;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(json) else {
        return Change::Nothing;
    };
    change_of(&json, own)
}

fn change_of(json: &serde_json::Value, own: &str) -> Change {
    let reason = json.get("reason").and_then(serde_json::Value::as_str);
    if matches!(
        reason,
        Some("SESSION_DELETED" | "YOU_LEFT" | "YOU_WERE_KICKED")
    ) {
        return Change::Ended;
    }
    let Some(session) = json.get("session") else {
        return Change::Nothing;
    };
    match from_json(session, own) {
        Some(read) if read.background => Change::Ended,
        Some(read) => Change::Now(read.jam),
        None => Change::Nothing,
    }
}

/// A Jam as Spotify describes it, and what is needed to act on it.
struct Read {
    jam: Jam,
    id: String,
    /// A solo session Spotify keeps for ordinary playback.
    background: bool,
}

/// The token that follows `socialsession/` in a link, or `sessions/join/` in
/// the address Spotify gives a session.
fn token_in(text: &str) -> Option<String> {
    let rest = ["socialsession/", "sessions/join/"]
        .into_iter()
        .find_map(|marker| text.split(marker).nth(1))?;
    let token = rest.split(|c: char| !c.is_ascii_alphanumeric()).next()?;
    (!token.is_empty()).then(|| token.to_owned())
}

fn invite(url: &str) -> Option<String> {
    match token_in(url) {
        Some(token) => Some(format!("{INVITE}{token}")),
        None => url.starts_with("https://").then(|| url.to_owned()),
    }
}

fn image_of(image: &str) -> Option<String> {
    match image.strip_prefix("spotify:image:") {
        Some(id) => Some(format!("https://i.scdn.co/image/{id}")),
        None => image.starts_with("https://").then(|| image.to_owned()),
    }
}

fn is_background(owner: bool, members: usize, in_person: bool, discoverable: bool) -> bool {
    owner && members <= 1 && in_person && !discoverable
}

/// The first of `keys` an object has: the case of the keys varies.
fn key<'a>(object: &'a serde_json::Value, keys: [&str; 2]) -> Option<&'a serde_json::Value> {
    keys.into_iter().find_map(|key| object.get(key))
}

fn text<'a>(object: &'a serde_json::Value, keys: [&str; 2]) -> &'a str {
    key(object, keys)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
}

fn members_of<'a>(
    listed: impl Iterator<Item = [&'a str; 4]>,
    owner: &str,
    owned: bool,
    own: &str,
) -> Vec<Member> {
    let mut members = listed
        .filter_map(|[id, username, name, image]| {
            let id = [id, username].into_iter().find(|id| !id.is_empty())?;
            Some(Member {
                id: id.to_owned(),
                name: [name, username, id]
                    .into_iter()
                    .find(|name| !name.is_empty())?
                    .to_owned(),
                image: image_of(image),
                host: !owner.is_empty() && (id == owner || username == owner),
                you: id == own || username == own,
            })
        })
        .collect::<Vec<_>>();
    if owned
        && !members.iter().any(|member| member.host)
        && let Some(you) = members.iter_mut().find(|member| member.you)
    {
        you.host = true;
    }
    members
}

fn from_json(session: &serde_json::Value, own: &str) -> Option<Read> {
    let owned = key(session, ["is_session_owner", "isSessionOwner"])
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let list = key(session, ["session_members", "sessionMembers"])
        .and_then(serde_json::Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let link = key(session, ["join_session_url", "joinSessionUrl"])
        .and_then(serde_json::Value::as_str)
        .filter(|_| owned)
        .and_then(invite);
    let listed = list.iter().map(|member| {
        let image = match text(member, ["image_url", "imageUrl"]) {
            "" => text(member, ["large_image_url", "largeImageUrl"]),
            image => image,
        };
        [
            text(member, ["id", "id"]),
            text(member, ["username", "username"]),
            text(member, ["display_name", "displayName"]),
            image,
        ]
    });
    let jam = Jam {
        members: members_of(
            listed,
            text(session, ["session_owner_id", "sessionOwnerId"]),
            owned,
            own,
        ),
        owner: owned,
        link,
    };
    let background = match key(session, ["active", "active"]).and_then(serde_json::Value::as_bool) {
        Some(active) => !active,
        None => {
            let in_person = key(session, ["initial_session_type", "initialSessionType"])
                .is_some_and(|kind| kind.as_str() == Some("IN_PERSON") || kind.as_i64() == Some(3));
            let discoverable = key(session, ["is_discoverable", "isDiscoverable"])
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            is_background(owned, jam.members.len(), in_person, discoverable)
        }
    };
    let id = key(session, ["session_id", "sessionId"])?
        .as_str()?
        .to_owned();
    Some(Read {
        jam,
        id,
        background,
    })
}

/// Spotify answers in JSON or in protobuf, depending on the request.
fn read(body: &[u8], own: &str) -> Option<Read> {
    if let Ok(json) = serde_json::from_slice::<serde_json::Value>(body) {
        return from_json(json.get("session").unwrap_or(&json), own);
    }
    let session = SocialSession::parse_from_bytes(body).ok()?;
    if session.session_id.is_empty() {
        return None;
    }
    let link = session
        .is_session_owner
        .then(|| invite(&session.join_session_url))
        .flatten();
    let listed = session.session_members.iter().map(|member| {
        let image = match member.image_url.is_empty() {
            true => &member.large_image_url,
            false => &member.image_url,
        };
        [&member.id, &member.username, &member.display_name, image].map(String::as_str)
    });
    let members = members_of(
        listed,
        &session.session_owner_id,
        session.is_session_owner,
        own,
    );
    let background = is_background(
        session.is_session_owner,
        members.len(),
        session.initial_session_type.enum_value_or_default() == SessionType::IN_PERSON,
        session.is_discoverable,
    );
    Some(Read {
        jam: Jam {
            members,
            owner: session.is_session_owner,
            link,
        },
        id: session.session_id.clone(),
        background,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_found_in_a_link_and_in_spotifys_own_address() {
        assert_eq!(
            token_in("https://open.spotify.com/socialsession/AbC123?si=x").as_deref(),
            Some("AbC123")
        );
        assert_eq!(
            token_in("https://spclient/sessions/join/Tok9").as_deref(),
            Some("Tok9")
        );
        assert_eq!(token_in("https://open.spotify.com/socialsession/"), None);
        assert_eq!(token_in("https://example.com/"), None);
    }

    #[test]
    fn only_plain_ids_go_into_a_path() {
        assert!(is_path_id("abc_-123"));
        assert!(!is_path_id(""));
        assert!(!is_path_id("a/b"));
        assert!(!is_path_id("a?b"));
    }

    #[test]
    fn a_json_session_names_the_host_you_and_the_link() {
        let body = br#"{"session_id":"s1","is_session_owner":true,
            "join_session_url":"https://open.spotify.com/socialsession/Tok9",
            "session_owner_id":"me","initial_session_type":"REMOTE",
            "session_members":[
              {"id":"me","username":"me","display_name":"Me","image_url":"spotify:image:i1"},
              {"id":"guest","username":"guest","display_name":"Guest"}]}"#;
        let read = read(body, "me").unwrap();
        assert!(!read.background);
        assert_eq!(read.id, "s1");
        assert_eq!(
            read.jam.link.as_deref(),
            Some("https://open.spotify.com/socialsession/Tok9")
        );
        let [me, guest] = &read.jam.members[..] else {
            panic!("two members")
        };
        assert!(me.host && me.you);
        assert_eq!(me.image.as_deref(), Some("https://i.scdn.co/image/i1"));
        assert!(!guest.host && !guest.you);
    }

    #[test]
    fn a_solo_in_person_session_is_no_jam() {
        let body = br#"{"session_id":"s","is_session_owner":true,
            "initial_session_type":"IN_PERSON",
            "session_members":[{"id":"me"}]}"#;
        assert!(read(body, "me").unwrap().background);
    }

    #[test]
    fn updates_end_or_replace_the_jam() {
        let ended = serde_json::json!({"reason": "YOU_WERE_KICKED"});
        assert_eq!(change_of(&ended, "me"), Change::Ended);
        let nothing = serde_json::json!({"reason": "USER_JOINED"});
        assert_eq!(change_of(&nothing, "me"), Change::Nothing);
        let json = serde_json::json!({"session": {"session_id": "s",
            "session_members": [{"id": "me", "display_name": "Me"}]}});
        let Change::Now(jam) = change_of(&json, "me") else {
            panic!("expected a Jam");
        };
        assert!(jam.members[0].you);
    }
}
