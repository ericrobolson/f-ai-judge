#![cfg(feature = "cli")]

use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Output, Stdio},
    thread,
    time::Duration,
};
use tiny_http::{Response, Server};

fn invoke(url: &str, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_f-judge"))
        .args(args)
        .env_clear()
        .env("F_JUDGE_BASE_URL", url)
        .env("JEV_API_KEY", "secret-test-key")
        .env("F_JUDGE_MODEL", "env-model")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

fn mock(args: &[&str], input: &str, status: u16, reply: Value) -> (Output, String, String) {
    let server = Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.server_addr());
    let capture = thread::spawn(move || {
        let Some(mut r) = server.recv_timeout(Duration::from_secs(3)).unwrap() else {
            return Default::default();
        };
        let head = format!("{} {} {:?}", r.method(), r.url(), r.headers()).to_lowercase();
        let mut body = String::new();
        r.as_reader().read_to_string(&mut body).unwrap();
        let _ = r.respond(Response::from_string(reply.to_string()).with_status_code(status));
        (head, body)
    });
    let out = invoke(&url, args, input);
    let (head, body) = capture.join().unwrap();
    assert!(head.contains("bearer secret-test-key"), "{head} {out:?}");
    (out, head, body)
}

fn ok(out: Output) -> String {
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}
fn parse(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}
fn noul(p: f64) -> Value {
    json!({"answers":{"result":{"type":"noul","noul":p}}})
}

#[test]
fn native_mixed() {
    let reply = json!({"model":"resolved","answers":{
        "bug":{"type":"noul","noul":0.9},
        "category":{"type":"choice","choice":"crash","probabilities":{"crash":0.8,"other":0.2},"confidence":0.8},
        "severity":{"type":"score","score":1.3,"legend":{"0":"a","1":"b","2":"c"},"probabilities":{"0":0,"1":0.7,"2":0.3},"confidence":0.7}},
        "usage":{"input_tokens":18,"output_tokens":4},"future":true});
    let mut input = parse(include_str!("../examples/mixed.json"));
    input["model"] = json!("pinned");
    input["future"] = json!([1, 2]);
    let (out, head, body) = mock(
        &["--long-context", "--pretty", "--verbose"],
        &input.to_string(),
        200,
        reply.clone(),
    );
    assert!(
        head.contains("post /v1/systemone") && head.contains("typesafe-danger-zone-long-context")
    );
    assert_eq!(parse(&body), input);
    let log = String::from_utf8_lossy(&out.stderr);
    assert!(log.contains("input_tokens=18") && !log.contains("Crashes"));
    assert_eq!(parse(&ok(out)), reply);
    for args in [
        ["--file", "examples/mixed.json"],
        ["run", "examples/mixed.json"],
    ] {
        let (out, _, body) = mock(&args, "", 200, reply.clone());
        assert_eq!(parse(&body)["model"], "env-model");
        assert_eq!(parse(&ok(out)), reply);
    }
}

#[test]
fn shortcuts() {
    let (out, _, body) = mock(
        &[
            "choose",
            "Classify",
            "a",
            "--option",
            "b=Bad",
            "--plain",
            "--model",
            "chosen",
            "--json-state",
        ],
        "[42]",
        200,
        json!({"answers":{"result":{"type":"choice","choice":"b"}}}),
    );
    assert_eq!(ok(out), "b\n");
    let req = parse(&body);
    assert_eq!(req["model"], "chosen");
    assert_eq!(req["state"], json!([42]));
    assert_eq!(
        req["questions"]["result"]["criteria"],
        json!({"a":null,"b":"Bad"})
    );
    let (out, _, body) = mock(
        &[
            "score",
            "Risk",
            "--level",
            "low",
            "--level",
            "high",
            "--plain",
            "--state-file",
            "examples/mixed.json",
        ],
        "",
        200,
        json!({"answers":{"result":{"type":"score","score":0.7}}}),
    );
    assert_eq!(ok(out), "0.7\n");
    assert_eq!(
        parse(&body)["state"],
        include_str!("../examples/mixed.json")
    );
    assert_eq!(
        parse(&body)["questions"]["result"]["criteria"],
        json!(["low", "high"])
    );
    let (out, _, body) = mock(
        &["--questions", "examples/questions.json"],
        "text",
        200,
        json!({"answers":{"breaking":{"type":"noul","noul":0.1},"risk":{"type":"score","score":1.2}}}),
    );
    ok(out);
    assert_eq!(
        parse(&body)["questions"],
        parse(include_str!("../examples/questions.json"))
    );
}

#[test]
fn decisions() {
    for (p, t, code) in [
        (0.5, "0.5", 0),
        (0.1, "0.9", 1),
        (0.6, "0.7", 2),
        (1.2, "0.5", 3),
    ] {
        let (out, _, _) = mock(&["check", "Yes?", "--threshold", t], "data", 200, noul(p));
        assert_eq!(out.status.code(), Some(code));
        assert!(out.stdout.is_empty());
    }
    let (out, _, body) = mock(
        &["ask", "Yes?", "--state", "text", "--plain"],
        "",
        200,
        noul(0.25),
    );
    assert_eq!(parse(&body)["state"], "text");
    assert_eq!(ok(out), "0.25\n");
}

#[test]
fn images() {
    let edges = json!({"top":0,"bottom":1,"left":0,"right":1});
    let answer = json!({"type":"box","box":edges,"confidence":0.9});
    for (args, key) in [
        (
            vec!["box", "Find", "--image", "LICENSE", "--plain"],
            "result",
        ),
        (
            vec![
                "run",
                "examples/box.json",
                "--part",
                "photo=LICENSE",
                "--plain",
            ],
            "target",
        ),
    ] {
        let (out, head, body) = mock(&args, "", 200, json!({"answers":{(key):answer}}));
        assert_eq!(parse(&ok(out)), edges);
        assert!(
            head.contains("typesafe-danger-zone-images") && head.contains("multipart/form-data")
        );
        assert!(body.contains("name=\"request\"") && body.contains(include_str!("../LICENSE")));
    }
    let input = json!({"state":"image-id","assets":{"image-id":{"type":"image","format":"png","data_base64":"YWJj"}},"questions":{"result":{"type":"noul","instructions":"ok?"}}});
    let (out, head, body) = mock(&[], &input.to_string(), 200, noul(1.0));
    ok(out);
    assert!(head.contains("typesafe-danger-zone-images"));
    assert_eq!(parse(&body)["assets"], input["assets"]);
}

#[test]
fn models_and_errors() {
    let (out, head, _) = mock(&["models"], "", 200, json!({"models":[]}));
    assert!(head.contains("get /v1/models"));
    ok(out);
    for status in [401, 422, 429, 500] {
        let (out, _, _) = mock(
            &["ask", "?"],
            "private",
            status,
            json!({"detail":[{"type":"missing","input":"private"}]}),
        );
        assert_eq!(out.status.code(), Some(3));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains(&status.to_string())
                && !err.contains("private")
                && !err.contains("secret-test-key")
        );
        assert!(out.stdout.is_empty());
    }
    let out = Command::new(env!("CARGO_BIN_EXE_f-judge"))
        .env_clear()
        .arg("models")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stderr).contains("TYPESAFE_API_KEY"));
    for args in [
        vec![],
        vec!["ask", "?", "--state", "a", "--state-file", "b"],
        vec!["run", "examples/box.json"],
        vec!["score", "?", "--level", "only"],
        vec!["--plain", "run", "examples/mixed.json"],
    ] {
        let out = invoke("http://127.0.0.1:1", &args, "invalid");
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        assert!(!String::from_utf8_lossy(&out.stderr).contains("request failed"));
    }
}

#[test]
fn timeout() {
    let _server = Server::http("127.0.0.1:0").unwrap();
    let out = invoke(
        &format!("http://{}", _server.server_addr()),
        &["models", "--timeout", "1"],
        "",
    );
    assert_eq!(out.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("timed out"),
        "{out:?}"
    );
}

#[test]
fn split_flags_and_timeout_overflow() {
    let out = Command::new(env!("CARGO_BIN_EXE_f-judge"))
        .env_clear()
        .env("F_JUDGE_TIMEOUT", u64::MAX.to_string())
        .arg("models")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(!String::from_utf8_lossy(&out.stderr).contains("TYPESAFE_API_KEY"));
    for args in [
        vec!["--state", "text", "ask", "?", "--state-file", "LICENSE"],
        vec!["--state-file", "LICENSE", "ask", "?", "--state", "text"],
        vec!["--plain", "ask", "?", "--pretty", "--state", "abc"],
        vec!["--pretty", "ask", "?", "--plain", "--state", "text"],
        vec!["--timeout", "18446744073709551615", "models"],
    ] {
        let out = invoke("http://127.0.0.1:1", &args, "");
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        assert!(!String::from_utf8_lossy(&out.stderr).contains("request failed"));
    }
}

#[test]
fn invalid_decisions_never_reach_stdout() {
    for (args, answer) in [
        (
            vec!["score", "?", "--level", "a", "--level", "b", "--plain"],
            json!({"type":"score","score":"oops"}),
        ),
        (
            vec!["choose", "?", "one", "two", "--plain"],
            json!({"type":"choice","choice":"three"}),
        ),
        (
            vec!["score", "?", "--level", "a", "--level", "b"],
            json!({"type":"score","score":1.1}),
        ),
        (
            vec!["box", "?", "--image", "LICENSE", "--plain"],
            json!({"type":"box","box":{"top":0,"bottom":1,"left":1,"right":0}}),
        ),
        (vec!["ask", "?"], json!({"type":"noul","noul":-0.01})),
    ] {
        let (out, _, _) = mock(&args, "data", 200, json!({"answers":{"result":answer}}));
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn loopback_skips_proxies_and_prefers_typesafe_key() {
    let proxy = Server::http("127.0.0.1:0").unwrap();
    let service = Server::http("127.0.0.1:0").unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_f-judge"))
        .args(["ask", "?", "--state", "private", "--timeout", "2"])
        .env_clear()
        .env("HTTP_PROXY", format!("http://{}", proxy.server_addr()))
        .env(
            "F_JUDGE_BASE_URL",
            format!("http://{}", service.server_addr()),
        )
        .env("TYPESAFE_API_KEY", "primary")
        .env("JEV_API_KEY", "secondary")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut req = service
        .recv_timeout(Duration::from_secs(2))
        .unwrap()
        .expect("expected direct connection");
    assert!(
        req.headers()
            .iter()
            .any(|h| h.field.equiv("Authorization") && h.value.as_str() == "Bearer primary")
    );
    let mut body = String::new();
    req.as_reader().read_to_string(&mut body).unwrap();
    assert_eq!(parse(&body)["model"], "jev-latest");
    req.respond(Response::from_string(noul(0.9).to_string()))
        .unwrap();
    ok(child.wait_with_output().unwrap());
    assert!(proxy.try_recv().unwrap().is_none());
}
