use actix_web::{HttpRequest, web};
use jsonwebtoken::{DecodingKey, EncodingKey, Header, TokenData, Validation, decode, encode};
use serde::{Deserialize, Serialize};

use crate::config::Config;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Claims {
    pub sub: String, // user id
    pub role: String,
    pub exp: usize,
}

pub fn create_token(user_id: &str, role: &str, secret: &str) -> Result<String, jsonwebtoken::errors::Error> {
    let expiration = chrono::Utc::now()
        .checked_add_signed(chrono::Duration::hours(24))
        .expect("valid timestamp")
        .timestamp() as usize;

    let claims = Claims {
        sub: user_id.to_string(),
        role: role.to_string(),
        exp: expiration,
    };

    encode(&Header::default(), &claims, &EncodingKey::from_secret(secret.as_bytes()))
}

pub fn decode_token(token: &str, secret: &str) -> Result<TokenData<Claims>, jsonwebtoken::errors::Error> {
    decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &Validation::default(),
    )
}

/// Extract claims from the Authorization header. Returns None if missing/invalid.
pub fn extract_claims(req: &HttpRequest, secret: &str) -> Option<Claims> {
    let auth_header = req.headers().get("Authorization")?.to_str().ok()?;
    let token = auth_header.strip_prefix("Bearer ")?;
    decode_token(token, secret).ok().map(|td| td.claims)
}

/// Require a valid JWT. Inserts Claims into request extensions.
pub fn require_auth(req: &HttpRequest) -> Result<Claims, actix_web::Error> {
    let config = req.app_data::<web::Data<Config>>()
        .expect("Config not found in app data");
    extract_claims(req, &config.jwt_secret).ok_or_else(|| {
        actix_web::error::ErrorUnauthorized("Missing or invalid token")
    })
}

/// Require a specific role (or higher). Role hierarchy: admin > moderator > user.
pub fn require_role(req: &HttpRequest, required: &str) -> Result<Claims, actix_web::Error> {
    let claims = require_auth(req)?;
    let level = role_level(&claims.role);
    let required_level = role_level(required);
    if level >= required_level {
        Ok(claims)
    } else {
        Err(actix_web::error::ErrorForbidden("Insufficient permissions"))
    }
}

fn role_level(role: &str) -> u8 {
    match role {
        "admin" => 3,
        "moderator" => 2,
        "user" => 1,
        _ => 0,
    }
}
