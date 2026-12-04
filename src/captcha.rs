//! Fluxer gates password login behind an ALTCHA v2 proof-of-work challenge.
//! There's nothing to click - we just do the work natively (it's faster than in a browser).

use base64::Engine;
use serde_json::{json, Value};

/// Solve the `altcha_challenge` from a `CAPTCHA_REQUIRED` error and return the
/// value for the `X-Captcha-Token` header.
pub fn solve(raw: &Value) -> Result<String, String> {
    let challenge: altcha::Challenge = serde_json::from_value(raw.clone()).map_err(|e| {
        format!("Unrecognised captcha format ({e}). Try signing in with a token instead.")
    })?;

    let solution = altcha::solve_challenge(altcha::SolveChallengeOptions::new(&challenge))
        .map_err(|e| format!("Captcha solver error: {e:?}"))?
        .ok_or_else(|| "Couldn't solve the anti-bot check in time.".to_string())?;

    // Parameters and signature must be sent back exactly as received.
    let payload = json!({
        "challenge": {
            "parameters": raw.get("parameters").cloned().unwrap_or(Value::Null),
            "signature": raw.get("signature").cloned().unwrap_or(Value::Null),
        },
        "solution": solution,
    });
    Ok(base64::engine::general_purpose::STANDARD.encode(payload.to_string()))
}
