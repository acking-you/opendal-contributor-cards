use std::fmt;

use wasm_bindgen::JsValue;

/// A failure the browser reported, kept as the browser gave it.
pub struct JsFailure(pub JsValue);

impl fmt::Debug for JsFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl fmt::Display for JsFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = js_sys::Reflect::get(&self.0, &JsValue::from_str("message"))
            .ok()
            .and_then(|m| m.as_string());
        match message.or_else(|| self.0.as_string()) {
            Some(m) => f.write_str(&m),
            None => f.write_str("a browser call failed"),
        }
    }
}

impl std::error::Error for JsFailure {}

#[derive(Debug, thiserror::Error)]
pub enum WebError {
    #[error("the page has no {0}")]
    Missing(&'static str),
    #[error("a browser call failed")]
    Js(#[source] JsFailure),
    #[error("the GPU")]
    Gl(#[from] cards_gl::GlError),
    #[error("{url} answered HTTP {status}")]
    Status { url: String, status: u16 },
    #[error("the contributor data")]
    Decode(#[from] cards_model::DecodeError),
}

impl From<JsValue> for WebError {
    fn from(v: JsValue) -> Self {
        WebError::Js(JsFailure(v))
    }
}

impl WebError {
    /// Logs the error and its causes to the console.
    pub fn log(&self) {
        let mut text = self.to_string();
        let mut cause = std::error::Error::source(self);
        while let Some(c) = cause {
            text.push_str(": ");
            text.push_str(&c.to_string());
            cause = c.source();
        }
        web_sys::console::error_1(&JsValue::from_str(&text));
    }
}
