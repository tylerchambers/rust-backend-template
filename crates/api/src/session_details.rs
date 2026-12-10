use crate::cookies::single_header;
use application::authentication::SignInDetails;
use axum::http::{HeaderMap, header};
use std::borrow::Cow;

/// Match recognizable families only: versions, models and arbitrary header text stay out of storage.
pub(super) fn device_label(headers: &HeaderMap) -> Cow<'static, str> {
    let agent = single_header(headers, header::USER_AGENT).unwrap_or_default();
    let browser = [
        ("Edg/", "Edge"),
        ("EdgA/", "Edge"),
        ("EdgiOS/", "Edge"),
        ("OPR/", "Opera"),
        ("SamsungBrowser/", "Samsung Internet"),
        ("FxiOS/", "Firefox"),
        ("Firefox/", "Firefox"),
        ("CriOS/", "Chrome"),
        ("Chrome/", "Chrome"),
        ("Chromium/", "Chromium"),
    ]
    .into_iter()
    .find_map(|(token, name)| agent.contains(token).then_some(name))
    .or_else(|| (agent.contains("Version/") && agent.contains("Safari/")).then_some("Safari"));
    let device = [
        ("iPad", "iPad"),
        ("iPhone", "iPhone"),
        ("iPod", "iPod"),
        ("Android", "Android"),
        ("CrOS", "ChromeOS"),
        ("Windows NT", "Windows"),
        ("Macintosh", "Mac"),
        ("Linux", "Linux"),
    ]
    .into_iter()
    .find_map(|(token, name)| agent.contains(token).then_some(name));
    match (browser, device) {
        (Some(browser), Some(device)) => Cow::Owned(format!("{browser} on {device}")),
        (Some(name), None) | (None, Some(name)) => Cow::Borrowed(name),
        (None, None) => Cow::Borrowed(SignInDetails::UNKNOWN.device_label),
    }
}

#[cfg(test)]
mod tests {
    use super::{HeaderMap, device_label, header};

    #[test]
    fn compatibility_tokens_do_not_hide_the_specific_browser_or_platform() {
        for (agent, expected) in [
            (
                "Mozilla/5.0 (Linux; Android 10) Chrome/120.0 Mobile Safari/537.36 EdgA/120.0",
                "Edge on Android",
            ),
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) FxiOS/120.0 Mobile Safari/605.1.15",
                "Firefox on iPhone",
            ),
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/120.0 Safari/537.36",
                "Chrome on Windows",
            ),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert(header::USER_AGENT, header::HeaderValue::from_static(agent));
            assert_eq!(device_label(&headers), expected);
        }
    }
}
