use std::collections::HashMap;
use std::sync::mpsc::Sender;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream, proxy};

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
