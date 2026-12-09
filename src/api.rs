//! Calls to this app's own server (`/api/...`). The session cookie goes along
//! automatically because the page and the API share an origin.

use gloo_net::http::{Request, RequestBuilder, Response};
use serde::de::DeserializeOwned;
use serde::Serialize;
use typing_core::api::ErrorBody;

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// 401: not signed in, the session ended, or a wrong password at sign-in.
    SignedOut(String),
    /// The server couldn't be reached.
    Network,
    /// Any other failure, with the server's explanation.
    Failed { status: u16, message: String },
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::SignedOut(m) => write!(f, "{m}"),
            ApiError::Network => write!(
                f,
                "Couldn't reach the Typing Coach server. Is it still running?"
            ),
            ApiError::Failed { message, .. } => write!(f, "{message}"),
        }
    }
}

async fn check(res: Result<Response, gloo_net::Error>) -> Result<Response, ApiError> {
    let res = res.map_err(|_| ApiError::Network)?;
    if res.ok() {
        return Ok(res);
    }
    let status = res.status();
    let text = res.text().await.unwrap_or_default();
    let message = serde_json::from_str::<ErrorBody>(&text)
        .map(|b| b.error)
        .unwrap_or_else(|_| format!("The server answered with an error ({status})."));
    Err(if status == 401 {
        ApiError::SignedOut(message)
    } else {
        ApiError::Failed { status, message }
    })
}

async fn json<T: DeserializeOwned>(res: Response) -> Result<T, ApiError> {
    res.json::<T>().await.map_err(|e| ApiError::Failed {
        status: 200,
        message: format!("Couldn't read the server's reply: {e}"),
    })
}

fn with_body<B: Serialize>(builder: RequestBuilder, body: &B) -> Result<Request, ApiError> {
    builder.json(body).map_err(|e| ApiError::Failed {
        status: 0,
        message: e.to_string(),
    })
}

pub async fn get<T: DeserializeOwned>(path: &str) -> Result<T, ApiError> {
    json(check(Request::get(path).send().await).await?).await
}

pub async fn post<B: Serialize, T: DeserializeOwned>(path: &str, body: &B) -> Result<T, ApiError> {
    let req = with_body(Request::post(path), body)?;
    json(check(req.send().await).await?).await
}

/// POST with a JSON body and an empty (204) reply.
pub async fn post_unit<B: Serialize>(path: &str, body: &B) -> Result<(), ApiError> {
    let req = with_body(Request::post(path), body)?;
    check(req.send().await).await.map(|_| ())
}

/// POST without a body, e.g. sign out.
pub async fn post_empty(path: &str) -> Result<(), ApiError> {
    check(Request::post(path).send().await).await.map(|_| ())
}

/// POST without a body that returns JSON.
pub async fn post_for<T: DeserializeOwned>(path: &str) -> Result<T, ApiError> {
    json(check(Request::post(path).send().await).await?).await
}

pub async fn put<B: Serialize, T: DeserializeOwned>(path: &str, body: &B) -> Result<T, ApiError> {
    let req = with_body(Request::put(path), body)?;
    json(check(req.send().await).await?).await
}

pub async fn delete(path: &str) -> Result<(), ApiError> {
    check(Request::delete(path).send().await).await.map(|_| ())
}

/// Encode one path segment, e.g. a word with an apostrophe.
pub fn segment(s: &str) -> String {
    String::from(js_sys::encode_uri_component(s))
}
