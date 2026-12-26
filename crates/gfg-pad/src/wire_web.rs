//! A browser's WebSocket.

use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::prelude::*;
use web_sys::{BinaryType, CloseEvent, MessageEvent, WebSocket};

pub enum News {
    Open,
    Frame(Vec<u8>),
    /// The relay answered `ask`.
    Answer,
    Closed(u16),
}

pub struct Wire {
    /// None if the browser would not even try the address.
    socket: Option<WebSocket>,
    news: Rc<RefCell<Vec<News>>>,
    _heard: Closure<dyn FnMut(MessageEvent)>,
    _opened: Closure<dyn FnMut()>,
    _closed: Closure<dyn FnMut(CloseEvent)>,
}

impl Wire {
    pub fn open(address: &str) -> Wire {
        let news = Rc::new(RefCell::new(Vec::new()));
        let to = Rc::clone(&news);
        let heard = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
            let data = e.data();
            to.borrow_mut()
                .push(match data.dyn_ref::<js_sys::ArrayBuffer>() {
                    Some(b) => News::Frame(js_sys::Uint8Array::new(b).to_vec()),
                    None => News::Answer,
                });
        });
        let to = Rc::clone(&news);
        let opened = Closure::<dyn FnMut()>::new(move || to.borrow_mut().push(News::Open));
        let to = Rc::clone(&news);
        let closed = Closure::<dyn FnMut(CloseEvent)>::new(move |e: CloseEvent| {
            to.borrow_mut().push(News::Closed(e.code()));
        });
        let socket = WebSocket::new(address).ok();
        match &socket {
            Some(s) => {
                s.set_binary_type(BinaryType::Arraybuffer);
                s.set_onmessage(Some(heard.as_ref().unchecked_ref()));
                s.set_onopen(Some(opened.as_ref().unchecked_ref()));
                s.set_onclose(Some(closed.as_ref().unchecked_ref()));
            }
            None => news.borrow_mut().push(News::Closed(1006)),
        }
        Wire {
            socket,
            news,
            _heard: heard,
            _opened: opened,
            _closed: closed,
        }
    }

    pub fn news(&mut self) -> Vec<News> {
        std::mem::take(&mut self.news.borrow_mut())
    }

    // A failed send means the socket is closing, and its close event says so.
    pub fn send(&mut self, frame: &[u8]) {
        if let Some(s) = &self.socket {
            let _ = s.send_with_u8_array(frame);
        }
    }

    pub fn ask(&mut self) {
        if let Some(s) = &self.socket {
            let _ = s.send_with_str("ping");
        }
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        if let Some(s) = &self.socket {
            s.set_onmessage(None);
            s.set_onopen(None);
            s.set_onclose(None);
            let _ = s.close();
        }
    }
}
