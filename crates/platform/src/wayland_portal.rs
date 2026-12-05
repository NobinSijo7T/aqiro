use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream, proxy};

static PORTAL_REQ_SEQ: AtomicU64 = AtomicU64::new(1);

#[proxy(
    interface = "org.freedesktop.portal.GlobalShortcuts",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait GlobalShortcuts {
    fn create_session(&self, options: HashMap<&str, Value<'_>>) -> zbus::Result<OwnedObjectPath>;

    fn bind_shortcuts(
        &self,
        session_handle: &OwnedObjectPath,
        shortcuts: Vec<(&str, HashMap<&str, Value<'_>>)>,
        parent_window: &str,
        options: HashMap<&str, Value<'_>>,
    ) -> zbus::Result<OwnedObjectPath>;
}

#[proxy(
    interface = "org.freedesktop.portal.FileChooser",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait FileChooser {
    fn open_file(
        &self,
        parent_window: &str,
        title: &str,
        options: HashMap<&str, Value<'_>>,
    ) -> zbus::Result<OwnedObjectPath>;
}

pub enum PortalBindResult {
    Bound,
    Unavailable(String),
}

pub fn format_portal_trigger(spec: &str) -> String {
    let mut parts = Vec::new();
    for raw in spec.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match raw.to_ascii_lowercase().as_str() {
            "alt" | "option" => parts.push("ALT".to_string()),
            "ctrl" | "control" => parts.push("CTRL".to_string()),
            "shift" => parts.push("SHIFT".to_string()),
            "super" | "meta" | "win" | "cmd" => parts.push("LOGO".to_string()),
            key => parts.push(key.to_ascii_lowercase()),
        }
    }
    parts.join("+")
}

pub fn start_wayland_portal_hotkey(spec: String, toggle_tx: Sender<()>) -> PortalBindResult {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<PortalBindResult>();

    let spawned = std::thread::Builder::new()
        .name("aqiro-wayland-portal".to_string())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                let _ = ready_tx.send(PortalBindResult::Unavailable(
                    "failed to initialize portal runtime".to_string(),
                ));
                return;
            };

            rt.block_on(async move {
                match run_portal_loop(&spec, toggle_tx, ready_tx).await {
                    Ok(()) => {}
                    Err(err) => {
                        tracing::debug!(?err, "wayland GlobalShortcuts portal loop ended");
                    }
                }
            });
        });

    if spawned.is_err() {
        return PortalBindResult::Unavailable("failed to spawn portal thread".to_string());
    }

    ready_rx
        .recv_timeout(std::time::Duration::from_millis(1200))
        .unwrap_or_else(|_| {
            PortalBindResult::Unavailable(
                "Wayland GlobalShortcuts portal timed out waiting for desktop prompt".to_string(),
            )
        })
}

async fn run_portal_loop(
    spec: &str,
    toggle_tx: Sender<()>,
    ready_tx: Sender<PortalBindResult>,
) -> zbus::Result<()> {
    let conn = match Connection::session().await {
        Ok(c) => c,
        Err(err) => {
            let _ = ready_tx.send(PortalBindResult::Unavailable(format!(
                "session D-Bus unavailable: {err}"
            )));
            return Err(err);
        }
    };

    let proxy = match GlobalShortcutsProxy::new(&conn).await {
        Ok(p) => p,
        Err(err) => {
            let _ = ready_tx.send(PortalBindResult::Unavailable(format!(
                "GlobalShortcuts portal unavailable: {err}"
            )));
            return Err(err);
        }
    };

    let token_suffix = std::process::id();
    let handle_token = format!("fa_req_{token_suffix}");
    let session_token = format!("fa_sess_{token_suffix}");

    let mut create_opts: HashMap<&str, Value<'_>> = HashMap::new();
    create_opts.insert("handle_token", Value::from(handle_token.as_str()));
    create_opts.insert("session_handle_token", Value::from(session_token.as_str()));

    let req_path = match proxy.create_session(create_opts).await {
        Ok(p) => p,
        Err(err) => {
            let _ = ready_tx.send(PortalBindResult::Unavailable(format!(
                "CreateSession failed: {err}"
            )));
            return Err(err);
        }
    };

    let Some(unique) = conn
        .unique_name()
        .map(|u| u.as_str().trim_start_matches(':').replace('.', "_"))
    else {
        let _ = ready_tx.send(PortalBindResult::Unavailable(
            "missing D-Bus unique name".to_string(),
        ));
        return Ok(());
    };

    let expected_session_path =
        format!("/org/freedesktop/portal/desktop/session/{unique}/{session_token}");
    let session_handle = match OwnedObjectPath::try_from(expected_session_path.as_str()) {
        Ok(p) => p,
        Err(err) => {
            let _ = ready_tx.send(PortalBindResult::Unavailable(format!(
                "invalid session object path: {err}"
            )));
            return Ok(());
        }
    };

    let _ = req_path;

    let trigger = format_portal_trigger(spec);
    let mut shortcut_props: HashMap<&str, Value<'_>> = HashMap::new();
    shortcut_props.insert("description", Value::from("Toggle AQIRO launcher"));
    shortcut_props.insert("preferred_trigger", Value::from(trigger.as_str()));

    let bind_opts: HashMap<&str, Value<'_>> = HashMap::new();
    if let Err(err) = proxy
        .bind_shortcuts(
            &session_handle,
            vec![("toggle-launcher", shortcut_props)],
            "",
            bind_opts,
        )
        .await
    {
        let _ = ready_tx.send(PortalBindResult::Unavailable(format!(
            "BindShortcuts failed: {err}"
        )));
        return Err(err);
    }

    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.GlobalShortcuts")?
        .member("Activated")?
        .build();
    let mut stream = MessageStream::for_match_rule(rule, &conn, None).await?;
    let _ = ready_tx.send(PortalBindResult::Bound);

    use futures_util_or_tokio::StreamExt;
    while let Some(msg) = stream.next().await {
        let Ok(msg) = msg else { continue };
        if let Ok((_sess, id, _ts, _opts)) =
            msg.body()
                .deserialize::<(OwnedObjectPath, String, u64, HashMap<String, OwnedValue>)>()
            && id == "toggle-launcher"
            && toggle_tx.send(()).is_err()
        {
            break;
        }
    }

    Ok(())
}

pub enum PortalFilePick {
    Selected(PathBuf),
    Cancelled,
    Unavailable,
}

pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let trimmed = uri.trim();
    let raw_path = trimmed
        .strip_prefix("file://localhost")
        .or_else(|| trimmed.strip_prefix("file://"))?;
    let bytes = raw_path.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            decoded.push(val);
            i += 3;
            continue;
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    let path_str = String::from_utf8(decoded).ok()?;
    if path_str.is_empty() {
        None
    } else {
        Some(PathBuf::from(path_str))
    }
}

pub fn pick_path_via_portal(title: &str, directory: bool) -> PortalFilePick {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return PortalFilePick::Unavailable;
    };
    rt.block_on(async move { run_file_chooser_portal(title, directory).await })
        .unwrap_or(PortalFilePick::Unavailable)
}

async fn run_file_chooser_portal(title: &str, directory: bool) -> zbus::Result<PortalFilePick> {
    let conn = Connection::session().await?;
    let proxy = FileChooserProxy::new(&conn).await?;

    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")?
        .member("Response")?
        .build();
    let mut stream = MessageStream::for_match_rule(rule, &conn, None).await?;

    let seq = PORTAL_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    let token = format!("aqiro_pick_{}_{seq}", std::process::id());
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token));
    options.insert("modal", Value::from(true));
    if directory {
        options.insert("directory", Value::from(true));
    }

    let request_path = proxy.open_file("", title, options).await?;

    use futures_util_or_tokio::StreamExt;
    while let Some(msg) = stream.next().await {
        let Ok(msg) = msg else { continue };
        let matches_request = msg
            .header()
            .path()
            .is_some_and(|p| p.as_str() == request_path.as_str());
        if !matches_request {
            continue;
        }
        if let Ok((response, results)) = msg
            .body()
            .deserialize::<(u32, HashMap<String, OwnedValue>)>()
        {
            if response != 0 {
                return Ok(PortalFilePick::Cancelled);
            }
            if let Some(uris_val) = results.get("uris")
                && let Ok(uris) = Vec::<String>::try_from(uris_val.clone())
            {
                for uri in uris {
                    if let Some(path) = file_uri_to_path(&uri) {
                        return Ok(PortalFilePick::Selected(path));
                    }
                }
            }
            return Ok(PortalFilePick::Cancelled);
        }
    }

    Ok(PortalFilePick::Unavailable)
}

mod futures_util_or_tokio {
    pub use std::pin::Pin;
    pub use std::task::{Context, Poll};

    pub trait StreamExt: Sized {
        fn next(&mut self) -> Next<'_, Self>;
    }

    impl StreamExt for zbus::MessageStream {
        fn next(&mut self) -> Next<'_, Self> {
            Next { stream: self }
        }
    }

    pub struct Next<'a, S> {
        stream: &'a mut S,
    }

    impl<S: zbus::export::futures_core::Stream + Unpin> std::future::Future for Next<'_, S> {
        type Output = Option<S::Item>;

        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            Pin::new(&mut *self.stream).poll_next(cx)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::file_uri_to_path;
    use std::path::PathBuf;

    #[test]
    fn decodes_portal_file_uris_cleanly() {
        assert_eq!(
            file_uri_to_path("file:///home/user/My%20Documents/Notes"),
            Some(PathBuf::from("/home/user/My Documents/Notes"))
        );
        assert_eq!(
            file_uri_to_path("file://localhost/tmp/project%2Balpha"),
            Some(PathBuf::from("/tmp/project+alpha"))
        );
        assert_eq!(file_uri_to_path("https://example.com/foo"), None);
        assert_eq!(file_uri_to_path("file://"), None);
    }
}
