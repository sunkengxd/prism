use actix_web::{HttpResponse, post, web};
use sqlx::SqlitePool;

use crate::config::Config;
use crate::middleware::auth::create_token;
use crate::models::{LoginRequest, RegisterRequest, UserPublic};

#[post("/api/auth/register")]
pub async fn register(
    pool: web::Data<SqlitePool>,
    body: web::Json<RegisterRequest>,
) -> HttpResponse {
    let id = uuid::Uuid::new_v4().to_string();
    let password_hash = match bcrypt::hash(&body.password, bcrypt::DEFAULT_COST) {
        Ok(h) => h,
        Err(_) => return HttpResponse::InternalServerError().json(serde_json::json!({"error": "Failed to hash password"})),
    };

    let result = sqlx::query(
        "INSERT INTO users (id, username, email, password_hash) VALUES (?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(&body.username)
    .bind(&body.email)
    .bind(&password_hash)
    .execute(pool.get_ref())
    .await;

    match result {
        Ok(_) => HttpResponse::Created().json(serde_json::json!({
            "id": id,
            "username": body.username,
            "message": "User registered successfully"
        })),
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("UNIQUE") {
                HttpResponse::Conflict().json(serde_json::json!({"error": "Username or email already taken"}))
            } else {
                log::error!("Registration error: {}", msg);
                HttpResponse::InternalServerError().json(serde_json::json!({"error": "Registration failed"}))
            }
        }
    }
}

#[post("/api/auth/login")]
pub async fn login(
    pool: web::Data<SqlitePool>,
    config: web::Data<Config>,
    body: web::Json<LoginRequest>,
) -> HttpResponse {
    let user = sqlx::query_as::<_, crate::models::User>(
        "SELECT * FROM users WHERE email = ?"
    )
    .bind(&body.email)
    .fetch_optional(pool.get_ref())
    .await;

    let user = match user {
        Ok(Some(u)) => u,
        Ok(None) => return HttpResponse::Unauthorized().json(serde_json::json!({"error": "Invalid credentials"})),
        Err(e) => {
            log::error!("Login query error: {}", e);
            return HttpResponse::InternalServerError().json(serde_json::json!({"error": "Login failed"}));
        }
    };

    match bcrypt::verify(&body.password, &user.password_hash) {
        Ok(true) => {}
        _ => return HttpResponse::Unauthorized().json(serde_json::json!({"error": "Invalid credentials"})),
    }

    let token = match create_token(&user.id, &user.role, &config.jwt_secret) {
        Ok(t) => t,
        Err(_) => return HttpResponse::InternalServerError().json(serde_json::json!({"error": "Token generation failed"})),
    };

    let public: UserPublic = user.into();
    HttpResponse::Ok().json(serde_json::json!({
        "token": token,
        "user": public,
    }))
}
