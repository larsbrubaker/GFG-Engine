//! A WebSocket for a desktop game: tungstenite on a thread of its own, which ends with the
//! `Wire` or the socket, whichever goes first.

use std::io::ErrorKind;
use std::net::TcpStream;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Error, Message, WebSocket};

pub enum News {
    Open,
    Frame(Vec<u8>),
    /// The relay answered `ask`.
    Answer,
    Closed(u16),
}

pub struct Wire {
    out: Sender<Message>,
    news: Receiver<News>,
}

/// How long the thread listens before it looks for something to send.
const TURN: Duration = Duration::from_millis(2);

impl Wire {
    pub fn open(address: &str) -> Wire {
        let (out, to_send) = channel();
        let (tell, news) = channel();
        let address = address.to_string();
        thread::spawn(move || {
            let code = match tungstenite::connect(&address) {
                Ok((socket, _)) => run(socket, &to_send, &tell),
                Err(_) => 1006,
            };
            // The game may have gone already.
            let _ = tell.send(News::Closed(code));
        });
        Wire { out, news }
    }

    pub fn news(&mut self) -> Vec<News> {
        self.news.try_iter().collect()
    }

    // A thread that has ended has already said why.
    pub fn send(&mut self, frame: &[u8]) {
        let _ = self.out.send(Message::binary(frame.to_vec()));
    }

    pub fn ask(&mut self) {
        let _ = self.out.send(Message::text("ping"));
    }
}

/// Passes messages both ways until the socket closes (its code) or the game lets go.
fn run(
    mut socket: WebSocket<MaybeTlsStream<TcpStream>>,
    to_send: &Receiver<Message>,
    tell: &Sender<News>,
) -> u16 {
    let tcp = match socket.get_ref() {
        MaybeTlsStream::Plain(s) => Some(s),
        MaybeTlsStream::Rustls(s) => Some(&s.sock),
        _ => None,
    };
    let ready = tcp.is_some_and(|s| {
        // Small messages, each of the moment: never held back to be sent together.
        s.set_nodelay(true).is_ok() && s.set_read_timeout(Some(TURN)).is_ok()
    });
    if !ready || tell.send(News::Open).is_err() {
        return 1006;
    }
    loop {
        loop {
            match to_send.try_recv() {
                Ok(m) => {
                    if socket.write(m).is_err() {
                        return 1006;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let _ = socket.close(None);
                    let _ = socket.flush();
                    return 1000;
                }
            }
        }
        if socket.flush().is_err() {
            return 1006;
        }
        let news = match socket.read() {
            Ok(Message::Binary(b)) => News::Frame(b.to_vec()),
            Ok(Message::Text(_)) => News::Answer,
            Ok(Message::Close(c)) => return c.map_or(1005, |c| c.code.into()),
            Ok(_) => continue,
            Err(Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                continue
            }
            Err(_) => return 1006,
        };
        if tell.send(news).is_err() {
            return 1000;
        }
    }
}
