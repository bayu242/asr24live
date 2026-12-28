//! Dev probe — does the GlobalShortcuts portal accept a session from
//! this exact process? xdg-desktop-portal ≥ 1.21 requires a host app
//! to register its app id (`org.freedesktop.host.portal.Registry`)
//! on the same D-Bus connection first, backed by an installed
//! `.desktop` file. This probe walks exactly the steps the daemon's
//! portal tier will take.
use ashpd::desktop::global_shortcuts::GlobalShortcuts;
use ashpd::desktop::CreateSessionOptions;
use ashpd::zbus;

const APP_ID: &str = "asr24live";

fn main() {
    smol::block_on(async {
        let conn = match zbus::Connection::session().await {
            Ok(c) => c,
            Err(e) => return println!("BUS FAILED: {e}"),
        };

        // 1. Register the host app id on this connection.
        let registry = match zbus::Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.host.portal.Registry",
        )
        .await
        {
            Ok(p) => p,
            Err(e) => return println!("REGISTRY PROXY FAILED: {e}"),
        };
        let options: std::collections::HashMap<&str, zbus::Variant> =
            std::collections::HashMap::new();
        match registry
            .call::<_, _, ()>("Register", &(APP_ID, options))
            .await
        {
            Ok(_) => println!("REGISTER OK ({APP_ID})"),
            Err(e) => println!("REGISTER FAILED: {e}"),
        }

        // 2. CreateSession on the same connection.
        match GlobalShortcuts::with_connection(conn).await {
            Ok(portal) => match portal.create_session(CreateSessionOptions::default()).await {
                Ok(_) => println!("PORTAL SESSION OK"),
                Err(e) => println!("PORTAL SESSION FAILED: {e}"),
            },
            Err(e) => println!("PORTAL PROXY FAILED: {e}"),
        }
    })
}
