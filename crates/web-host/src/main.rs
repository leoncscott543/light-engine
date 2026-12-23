mod session;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use session::Session;
use tiny_http::{Header, Method, Request, Response, Server};

const MAX_SESSIONS: usize = 16;
const SESSION_IDLE: Duration = Duration::from_secs(120);

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let address: SocketAddr = match args.as_slice() {
        [] => "127.0.0.1:8080".parse()?,
        [flag, address] if flag == "--bind" => address.parse()?,
        [flag] if flag == "--help" || flag == "-h" => {
            println!("Usage: light-web [--bind 127.0.0.1:8080]");
            return Ok(());
        }
        _ => return Err("Usage: light-web [--bind 127.0.0.1:8080]".into()),
    };
    let server = Server::http(address)?;
    println!("Light preview listening at http://{}", server.server_addr());
    let mut sessions = HashMap::new();
    loop {
        if let Some(request) = server.recv_timeout(Duration::from_secs(1))? {
            let reply = route(&request, &mut sessions);
            if let Err(error) = request.respond(reply.into_response()) {
                eprintln!("Failed to send response: {error}");
            }
        }
        sessions.retain(|_, session| session.last_seen.elapsed() < SESSION_IDLE);
    }
}

struct Reply {
    status: u16,
    content_type: &'static str,
    body: String,
}

impl Reply {
    fn text(content_type: &'static str, body: &str) -> Self {
        Self {
            status: 200,
            content_type,
            body: body.to_owned(),
        }
    }

    fn json(status: u16, data: Value) -> Self {
        Self {
            status,
            content_type: "application/json; charset=utf-8",
            body: data.to_string(),
        }
    }

    fn error(status: u16, message: impl ToString) -> Self {
        Self::json(status, json!({ "error": message.to_string() }))
    }

    fn into_response(self) -> Response<std::io::Cursor<Vec<u8>>> {
        let mut response = Response::from_string(self.body).with_status_code(self.status);
        for (name, value) in [
            ("Content-Type", self.content_type),
            ("Cache-Control", "no-store"),
            ("X-Content-Type-Options", "nosniff"),
            ("Referrer-Policy", "no-referrer"),
            (
                "Content-Security-Policy",
                "default-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'",
            ),
        ] {
            response.add_header(Header::from_bytes(name, value).expect("valid static header"));
        }
        response
    }
}

fn header<'a>(request: &'a Request, key: &'static str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|header| header.field.equiv(key))
        .map(|header| header.value.as_str())
}

fn route(request: &Request, sessions: &mut HashMap<String, Session>) -> Reply {
    let path = request.url();
    if request.method() == &Method::Get {
        match path {
            "/" => return Reply::text("text/html; charset=utf-8", light_web::INDEX),
            "/light.css" => return Reply::text("text/css; charset=utf-8", light_web::STYLE),
            "/light.js" => return Reply::text("text/javascript; charset=utf-8", light_web::CLIENT),
            "/healthz" => return Reply::json(200, json!({ "status": "ok", "provider": "mock" })),
            _ => {}
        }
    }
    if !path.starts_with("/api/") {
        return Reply::error(404, "Page not found");
    }
    if header(request, "X-Light-Preview") != Some("1") {
        return Reply::error(400, "Missing preview request header");
    }
    if path == "/api/session" && request.method() == &Method::Post {
        if let Some(token) = header(request, "X-Light-Session")
            && let Some(session) = sessions.get_mut(token)
        {
            session.last_seen = Instant::now();
            return Reply::json(200, json!({ "session": token }));
        }
        if sessions.len() >= MAX_SESSIONS {
            return Reply::error(503, "All preview sessions are busy. Try again in a moment.");
        }
        let mut random = [0u8; 16];
        if getrandom::fill(&mut random).is_err() {
            return Reply::error(503, "Could not create a session. Try again.");
        }
        let token = format!("{:032x}", u128::from_be_bytes(random));
        let Ok(session) = Session::new() else {
            return Reply::error(503, "Could not start the Light session. Try again.");
        };
        sessions.insert(token.clone(), session);
        return Reply::json(201, json!({ "session": token }));
    }
    let Some(session) =
        header(request, "X-Light-Session").and_then(|token| sessions.get_mut(token))
    else {
        return Reply::error(410, "This session has ended. Open a new preview session.");
    };
    session.last_seen = Instant::now();
    session.refresh();
    match (request.method(), path) {
        (&Method::Get, "/api/state") => Reply::json(200, session.state()),
        (&Method::Post, _) => {
            let result = if let Some(command) = path.strip_prefix("/api/sim/") {
                session.command(command)
            } else if let Some(bench) = path.strip_prefix("/api/bench/") {
                session.benchmark(bench)
            } else {
                return Reply::error(404, "Unknown preview action");
            };
            match result {
                Ok(()) => Reply::json(202, json!({ "accepted": true })),
                Err(error) => Reply::error(409, error),
            }
        }
        _ => Reply::error(404, "Unknown preview action"),
    }
}
