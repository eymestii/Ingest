mod http;
mod m3u8;
mod routes;

use crate::stream::Publisher;
use std::io;
use std::sync::{mpsc, Arc, Mutex};
use tiny_http::{Request, Server};

const HTTP_WORKERS: usize = 16;

struct Job {
    request: Request,
    publisher: Arc<Publisher>,
}

pub fn serve(publisher: Arc<Publisher>, bind: &str) -> io::Result<()> {
    let server = Server::http(bind).map_err(|e| io::Error::other(e.to_string()))?;
    let (tx, rx) = mpsc::channel::<Job>();
    let rx = Arc::new(Mutex::new(rx));

    for i in 0..HTTP_WORKERS {
        let rx = rx.clone();
        std::thread::Builder::new()
            .name(format!("hls-http-{i}"))
            .spawn(move || loop {
                let job = {
                    let guard = rx.lock().unwrap();
                    guard.recv()
                };
                match job {
                    Ok(Job { request, publisher }) => {
                        let response = routes::handle(&request, &publisher);
                        let _ = request.respond(response);
                    }
                    Err(_) => break,
                }
            })?;
    }

    std::thread::Builder::new()
        .name("hls-accept".into())
        .spawn(move || {
            for request in server.incoming_requests() {
                let job = Job {
                    request,
                    publisher: publisher.clone(),
                };
                if tx.send(job).is_err() {
                    eprintln!("hls: no quedan workers vivos");
                    break;
                }
            }
        })?;

    Ok(())
}
