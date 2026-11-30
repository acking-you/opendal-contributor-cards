//! Fetching the data and the pictures.

use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlImageElement, Response};

use crate::error::WebError;

pub async fn bytes(url: &str) -> Result<Vec<u8>, WebError> {
    let window = crate::dom::window()?;
    let resp: Response = JsFuture::from(window.fetch_with_str(url))
        .await?
        .dyn_into()?;
    if !resp.ok() {
        return Err(WebError::Status {
            url: url.to_owned(),
            status: resp.status(),
        });
    }
    let buf = JsFuture::from(resp.array_buffer()?).await?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

pub async fn image(url: &str) -> Result<HtmlImageElement, WebError> {
    let im = HtmlImageElement::new()?;
    im.set_decoding("async");
    im.set_src(url);
    JsFuture::from(im.decode()).await?;
    Ok(im)
}
