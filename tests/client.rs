#![cfg(any(feature = "sync", feature = "async"))]
use f_judge::{Config, Error, Question, Request};
use serde_json::{Value, json};
use std::{thread, time::Duration};
use tiny_http::{Response, Server};

fn mock() -> (Config, thread::JoinHandle<()>) {
    let server = Server::http("127.0.0.1:0").unwrap();
    let config = Config::new("test")
        .base_url(format!("http://{}/api", server.server_addr()))
        .long_context(true);
    let handle = thread::spawn(move || {
        for (path, status, reply) in [
            ("models", 200, json!({"models":[]})),
            (
                "systemone",
                200,
                json!({"answers":{"ok":{"type":"noul","noul":0.9,"score":999},"unexpected":{"type":"score","score":999}},"extra":42}),
            ),
            (
                "systemone",
                200,
                json!({"answers":{"ok":{"type":"noul","noul":2}}}),
            ),
            (
                "systemone",
                422,
                json!({"detail":[{"type":"bad_input","msg":"private"}]}),
            ),
        ] {
            let mut req = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(req.url(), format!("/api/v1/{path}"));
            let header = |key: &'static str| {
                req.headers()
                    .iter()
                    .find(|h| h.field.equiv(key))
                    .unwrap()
                    .value
                    .as_str()
            };
            assert_eq!(header("Authorization"), "Bearer test");
            if path != "models" {
                assert_eq!(header("TypeSafe-Danger-Zone-Long-Context"), "true");
                let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
                assert_eq!(
                    body,
                    json!({"model":"jev-latest","state":"hello","questions":{"ok":{"type":"noul","instructions":"Greeting?"}}})
                );
            }
            req.respond(Response::from_string(reply.to_string()).with_status_code(status))
                .unwrap();
        }
    });
    (config, handle)
}
fn request() -> Request {
    Request::new("hello").question("ok", Question::ask("Greeting?"))
}
fn check_error(err: Error) {
    assert!(matches!(err, Error::Api { status: 422, .. }));
    assert!(err.to_string().contains("bad_input"));
    assert!(!format!("{err:?}").contains("private"));
}

#[cfg(feature = "sync")]
#[test]
fn blocking() {
    use f_judge::blocking::Client;
    assert!(Client::new(Config::new("test").base_url("http://example.org")).is_err());
    let (config, server) = mock();
    let client = Client::new(config).unwrap();
    assert_eq!(client.models().unwrap()["models"], json!([]));
    let reply = client.execute(request()).unwrap();
    assert_eq!(reply.answer("ok").unwrap().probability().unwrap(), 0.9);
    assert!(reply.answer("ok").unwrap().score().is_err());
    assert!(reply.answer("unexpected").is_err());
    assert_eq!(reply.into_json()["extra"], 42);
    assert!(matches!(
        client.execute(request()),
        Err(Error::InvalidResponse(_))
    ));
    check_error(client.execute(request()).unwrap_err());
    server.join().unwrap();
}
#[cfg(feature = "async")]
#[tokio::test]
async fn asynchronous() {
    let (config, server) = mock();
    let client = f_judge::Client::new(config).unwrap();
    assert!(client.execute_json(json!({"state":"bad"})).await.is_err());
    assert_eq!(client.models().await.unwrap()["models"], json!([]));
    let reply = client.execute(request()).await.unwrap();
    assert_eq!(reply.answer("ok").unwrap().probability().unwrap(), 0.9);
    assert!(reply.answer("ok").unwrap().score().is_err());
    assert!(reply.answer("unexpected").is_err());
    assert!(matches!(
        client.execute(request()).await,
        Err(Error::InvalidResponse(_))
    ));
    check_error(client.execute(request()).await.unwrap_err());
    server.join().unwrap();
}

#[cfg(all(unix, feature = "sync"))]
#[test]
fn reject_special_files_before_open() {
    use std::os::unix::net::UnixListener;
    let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let _socket = UnixListener::bind(&path).unwrap();
    let client =
        f_judge::blocking::Client::new(Config::new("test").base_url("http://127.0.0.1:1")).unwrap();
    let result = client.execute(request().images([&path]).unwrap());
    std::fs::remove_file(path).unwrap();
    assert!(matches!(result, Err(Error::InvalidRequest(_))));
}

#[cfg(feature = "async")]
#[tokio::test]
async fn multipart() {
    let server = Server::http("127.0.0.1:0").unwrap();
    let config = Config::new("test").base_url(format!("http://{}", server.server_addr()));
    let handle = thread::spawn(move || {
        let mut req = server
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert!(
            req.headers()
                .iter()
                .any(|h| h.field.equiv("TypeSafe-Danger-Zone-Images"))
        );
        let mut body = String::new();
        req.as_reader().read_to_string(&mut body).unwrap();
        assert!(body.contains("name=\"photo\"") && body.contains(include_str!("../LICENSE")));
        let reply = json!({"answers":{"target":{"type":"box","box":{"left":0,"right":1,"top":0,"bottom":1}}}});
        req.respond(Response::from_string(reply.to_string()))
            .unwrap();
    });
    let client = f_judge::Client::new(config).unwrap();
    let request =
        Request::from_json(serde_json::from_str(include_str!("../examples/box.json")).unwrap())
            .unwrap();
    assert!(matches!(
        client.execute(request.clone()).await,
        Err(Error::InvalidRequest(_))
    ));
    let response = client
        .execute(request.part("photo", "LICENSE").unwrap())
        .await
        .unwrap();
    assert_eq!(
        response.answer("target").unwrap().bounding_box().unwrap()["right"],
        1
    );
    handle.join().unwrap();
}
