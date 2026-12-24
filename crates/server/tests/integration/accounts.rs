//! The `server accounts` subcommand keeps the allowlist: run as the built
//! binary against a temporary `SQLite` file, the way the host runs it over ssh.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use server::db::{self, MIGRATOR};

use crate::common::{self, TempDb};

/// The built `server` binary with `args`, against `db`. The sign-in
/// providers' variables are cleared, so a dev `.env` sourced into the shell
/// running the tests can't turn a provider on, or stop the binary starting.
fn binary(db: &TempDb, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_server"));
    command.args(args).env("DATABASE_URL", db.url());
    for name in [
        "ELDRITCH_PUBLIC_ORIGIN",
        "ELDRITCH_GITHUB_CLIENT_ID",
        "ELDRITCH_GITHUB_CLIENT_SECRET",
        "ELDRITCH_GOOGLE_CLIENT_ID",
        "ELDRITCH_GOOGLE_CLIENT_SECRET",
    ] {
        command.env_remove(name);
    }
    command
}

/// Run the built `server` binary with `args` against `db`.
///
/// `RUST_LOG=debug` makes the server log everything it would, so a test
/// reading `list`'s stdout also checks no log line lands there.
fn server(db: &TempDb, args: &[&str]) -> Output {
    binary(db, args)
        .env("RUST_LOG", "debug")
        .output()
        .expect("run the server binary")
}

/// Run `server accounts <args>` and require it to succeed.
fn accounts(db: &TempDb, args: &[&str]) -> Output {
    let output = server(db, &[&["accounts"], args].concat());
    assert!(
        output.status.success(),
        "`server accounts {}` failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

/// Run `server accounts <args>` and require it to fail; return its stderr.
fn refused(db: &TempDb, args: &[&str]) -> String {
    let output = server(db, &[&["accounts"], args].concat());
    assert!(
        !output.status.success(),
        "`server accounts {}` should have been refused",
        args.join(" ")
    );
    String::from_utf8(output.stderr).expect("utf-8 stderr")
}

/// `server accounts list`'s stdout.
fn list(db: &TempDb) -> String {
    String::from_utf8(accounts(db, &["list"]).stdout).expect("utf-8 stdout")
}

#[test]
fn an_added_account_is_listed() {
    let db = TempDb::new("accounts");

    accounts(&db, &["add", "--name", "User1", "user1@gmail.com"]);

    assert_eq!(list(&db), "1\tUser1\tuser1@gmail.com\tenabled\n");
}

#[test]
fn an_email_another_entry_holds_is_refused_naming_that_entry() {
    let db = TempDb::new("accounts");
    accounts(&db, &["add", "--name", "User1", "user1@gmail.com"]);

    for email in ["user1@gmail.com", "USER1@gmail.com"] {
        let stderr = refused(&db, &["add", "--name", "User2", "user2@x.com", email]);
        assert!(
            stderr.contains("user1@gmail.com is already on entry 1 (User1)"),
            "refusal should name User1's entry: {stderr}"
        );
    }

    // Nothing of a refused entry is kept, not even its other email.
    assert_eq!(list(&db), "1\tUser1\tuser1@gmail.com\tenabled\n");
}

#[test]
fn one_entry_holds_several_emails_lowercased() {
    let db = TempDb::new("accounts");

    accounts(
        &db,
        &[
            "add",
            "--name",
            "User1",
            "User1@Work.com",
            "user1@gmail.com",
        ],
    );

    assert_eq!(
        list(&db),
        "1\tUser1\tuser1@gmail.com, user1@work.com\tenabled\n"
    );
}

#[test]
fn a_removed_entry_is_listed_disabled() {
    let db = TempDb::new("accounts");
    accounts(&db, &["add", "--name", "User1", "user1@gmail.com"]);
    accounts(&db, &["add", "--name", "User2", "user2@x.com"]);

    accounts(&db, &["remove", "USER1@gmail.com"]);
    accounts(&db, &["remove", "2"]);

    assert_eq!(
        list(&db),
        "1\tUser1\tuser1@gmail.com\tdisabled\n2\tUser2\tuser2@x.com\tdisabled\n"
    );
}

/// `remove` reads an email the way `add` stored it: trimmed and lowercased.
#[test]
fn removing_by_a_padded_mixed_case_email_disables_its_entry() {
    let db = TempDb::new("accounts");
    accounts(&db, &["add", "--name", "User1", "user1@gmail.com"]);

    accounts(&db, &["remove", " USER1@gmail.com "]);

    assert_eq!(list(&db), "1\tUser1\tuser1@gmail.com\tdisabled\n");
}

#[test]
fn removing_an_entry_nobody_holds_is_refused() {
    let db = TempDb::new("accounts");
    accounts(&db, &["add", "--name", "User1", "user1@gmail.com"]);

    let by_email = refused(&db, &["remove", "nobody@x.com"]);
    assert!(
        by_email.contains("no entry matches nobody@x.com"),
        "{by_email}"
    );
    let by_id = refused(&db, &["remove", "7"]);
    assert!(by_id.contains("no entry matches 7"), "{by_id}");

    assert_eq!(list(&db), "1\tUser1\tuser1@gmail.com\tenabled\n");
}

/// Removing an entry ends its sessions: the cookie User1 signed in with fails
/// on User1's next request and on User1's next connect. User2, signed in too,
/// is untouched.
#[tokio::test]
async fn removing_an_entry_ends_its_sessions() {
    let db = TempDb::new("accounts-sessions");
    let pool = db::connect_pool(&db.url()).await.expect("open the file");
    MIGRATOR.run(&pool).await.expect("migrate");
    let campaign = common::create_game(&pool, "g-removed").await.campaign_id;
    accounts(&db, &["add", "--name", "User1", "user1@gmail.com"]);
    accounts(&db, &["add", "--name", "User2", "user2@x.com"]);
    let addr = common::serve_dev_auth(pool, true).await;
    let user1 = common::sign_in_over_http(addr, "User1").await;
    let user2 = common::sign_in_over_http(addr, "User2").await;

    accounts(&db, &["remove", "user1@gmail.com"]);

    assert_eq!(
        common::me(addr, Some(&user1)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let mut ws = common::connect_with(addr, campaign.as_str(), Some(&user1)).await;
    common::assert_closed_unauthenticated(&mut ws).await;
    assert_eq!(
        common::me(addr, Some(&user2)).await.status(),
        StatusCode::OK
    );
}

#[test]
fn with_no_subcommand_the_binary_serves() {
    let db = TempDb::new("accounts-serve");

    let responses = serve_binary(&db, &[], &["/health", "/auth/dev"]);

    assert!(
        responses[0].starts_with("HTTP/1.1 200"),
        "/health should answer 200: {}",
        responses[0]
    );
    assert!(
        responses[1].starts_with("HTTP/1.1 404"),
        "without --dev-auth the dev picker is absent: {}",
        responses[1]
    );
}

#[test]
fn with_dev_auth_the_binary_serves_the_dev_picker() {
    let db = TempDb::new("accounts-dev-auth");
    accounts(&db, &["add", "--name", "User1", "user1@gmail.com"]);

    let responses = serve_binary(&db, &["--dev-auth"], &["/auth/dev"]);

    assert!(
        responses[0].starts_with("HTTP/1.1 200") && responses[0].contains(">User1</button>"),
        "the dev picker should list User1: {}",
        responses[0]
    );
}

/// Start the built binary with `args` against `db`, `GET` each of `paths`
/// once it is listening, stop it, and return the raw responses in order.
///
/// The server binds port 0 and the test reads the port it got from its log, so
/// no other test's server can be on it.
fn serve_binary(db: &TempDb, args: &[&str], paths: &[&str]) -> Vec<String> {
    let mut child = binary(db, args)
        .env("ELDRITCH_BIND", "127.0.0.1:0")
        .env("RUST_LOG", "info")
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the server binary");

    let port = listening_port(&mut child);
    let responses = paths
        .iter()
        .map(|path| get(port, path).expect("the server answers"))
        .collect();
    child.kill().expect("stop the server");
    child.wait().expect("reap the server");
    responses
}

/// The port `child` logs that it is listening on. Panics with the server's own
/// output if it exits first, or if it logs no port within 30 seconds.
fn listening_port(child: &mut Child) -> u16 {
    let stdout = child.stdout.take().expect("stdout is piped");
    let (sender, lines) = mpsc::channel();
    // Reads until the server exits, so its log never fills the pipe.
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = sender.send(line);
        }
    });

    let deadline = Instant::now() + Duration::from_secs(30);
    let mut log = String::new();
    let failure = loop {
        match lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => {
                if let Some((_, address)) = line.split_once("listening on http://") {
                    let address: SocketAddr = address.parse().expect("the logged address");
                    return address.port();
                }
                log.push_str(&line);
                log.push('\n');
            }
            Err(RecvTimeoutError::Disconnected) => break "exited before listening",
            Err(RecvTimeoutError::Timeout) => break "wasn't listening after 30 seconds",
        }
    };
    let _ = child.kill();
    let status = child.wait().expect("reap the server");
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .expect("stderr is piped")
        .read_to_string(&mut stderr)
        .expect("utf-8 stderr");
    panic!("the server {failure} ({status}):\n{log}{stderr}");
}

/// `GET path` on `port` with a loopback `Host`, or `None` if the connection
/// fails.
fn get(port: u16, path: &str) -> Option<String> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).ok()?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).ok()?;
    let mut response = String::new();
    stream.read_to_string(&mut response).ok()?;
    Some(response)
}
