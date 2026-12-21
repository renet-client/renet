//! `Http` + `HttpRequest` against a one-shot HTTP server on 127.0.0.1
//! (no outside network). Characterization, not a differential test.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use renet_engine::http::{Http, HttpConfig, HttpRequest, HttpState, user_agent};
use renet_engine::jobs::{FnJob, JobPool};

/// Serves `responses` one connection each; sends every request head back.
fn serve(responses: Vec<Vec<u8>>) -> (u16, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for resp in responses {
            let (mut s, _) = listener.accept().unwrap();
            let mut head = Vec::new();
            let mut b = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if s.read(&mut b).unwrap() == 0 {
                    break;
                }
                head.push(b[0]);
            }
            tx.send(String::from_utf8_lossy(&head).into_owned())
                .unwrap();
            s.write_all(&resp).unwrap();
        }
    });
    (port, rx)
}

fn response(status: &str, body: &str, extra: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{body}",
        body.len()
    )
    .into_bytes()
}

#[test]
fn get_json_status_and_sha256() {
    let (port, heads) = serve(vec![
        response(
            "200 OK",
            "{\"a\":[1,2]}",
            "Date: Sat, 19 Dec 2026 10:00:00 GMT\r\nLast-Modified: Sat, 19 Dec 2026 09:00:00 GMT\r\n",
        ),
        response("404 Not Found", "nope", ""),
        response("200 OK", "abc", ""),
    ]);
    let http = Http::init(
        Duration::from_millis(100),
        HttpConfig {
            http_allow_insecure: true,
            ..Default::default()
        },
    )
    .expect("http init");

    let mut req = HttpRequest::get(&format!("http://127.0.0.1:{port}/servers.json"));
    req.header_string("X-Test", "1");
    let req = Arc::new(req);
    http.run(req.clone());
    req.wait();
    assert_eq!(req.state(), HttpState::Done);
    assert_eq!(req.status_code(), 200);
    assert_eq!(req.result(), b"{\"a\":[1,2]}");
    assert!(req.result_json().is_some());
    assert_eq!(req.result_last_modified(), Some(1_797_670_800));
    let head = heads.recv().unwrap();
    assert!(head.starts_with("GET /servers.json HTTP/1.1\r\n"), "{head}");
    assert!(
        head.contains(&format!("User-Agent: {}\r\n", user_agent())),
        "{head}"
    );
    assert!(head.contains("X-Test: 1\r\n"), "{head}");

    // fail_on_error_status is on by default
    let req = Arc::new(HttpRequest::get(&format!(
        "http://127.0.0.1:{port}/missing"
    )));
    http.run(req.clone());
    req.wait();
    // (StatusCode() asserts DONE upstream, so only the state is checked)
    assert_eq!(req.state(), HttpState::Error);
    heads.recv().unwrap();

    // a wrong expected SHA256 fails the request
    let mut req = HttpRequest::get(&format!("http://127.0.0.1:{port}/x"));
    req.expect_sha256([0; 32]);
    let req = Arc::new(req);
    http.run(req.clone());
    req.wait();
    assert_eq!(req.state(), HttpState::Error);
    heads.recv().unwrap();

    // plain http is refused unless http_allow_insecure is set
    http.set_config(HttpConfig::default());
    let req = Arc::new(HttpRequest::get(&format!("http://127.0.0.1:{port}/y")));
    http.run(req.clone());
    req.wait();
    assert_eq!(req.state(), HttpState::Error);
    http.shutdown();
}

#[test]
fn job_pool_runs_jobs() {
    let mut pool = JobPool::new();
    pool.init(2);
    let (tx, rx) = mpsc::channel();
    let mut jobs = Vec::new();
    for i in 0..20 {
        let tx = tx.clone();
        let job = FnJob::new(move || tx.send(i).unwrap());
        pool.add(job.clone());
        jobs.push(job);
    }
    let mut got: Vec<i32> = (0..20)
        .map(|_| rx.recv_timeout(Duration::from_secs(10)).unwrap())
        .collect();
    got.sort();
    assert_eq!(got, (0..20).collect::<Vec<_>>());
    pool.shutdown();
}
