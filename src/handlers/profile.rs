use actix_multipart::Multipart;
use actix_web::{HttpRequest, HttpResponse, get, put, web};
use futures_util::StreamExt;
use sqlx::SqlitePool;
use std::io::Write;

use crate::config::Config;
use crate::middleware::auth::require_auth;
use crate::models::{UpdateProfileRequest, UserPublic};

#[get("/api/profile")]
pub async fn get_profile(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
) -> HttpResponse {
    let claims = match require_auth(&req) {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    let user = sqlx::query_as::<_, crate::models::User>("SELECT * FROM users WHERE id = ?")
        .bind(&claims.sub)
        .fetch_optional(pool.get_ref())
        .await;

    match user {
        Ok(Some(u)) => HttpResponse::Ok().json(UserPublic::from(u)),
        Ok(None) => HttpResponse::NotFound().json(serde_json::json!({"error": "User not found"})),
        Err(e) => {
            log::error!("Profile fetch error: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({"error": "Failed to fetch profile"}))
        }
    }
}

#[put("/api/profile")]
pub async fn update_profile(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
    body: web::Json<UpdateProfileRequest>,
) -> HttpResponse {
    let claims = match require_auth(&req) {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    let result = sqlx::query(
        "UPDATE users SET display_name = COALESCE(?, display_name), bio = COALESCE(?, bio), updated_at = datetime('now') WHERE id = ?"
    )
    .bind(&body.display_name)
    .bind(&body.bio)
    .bind(&claims.sub)
    .execute(pool.get_ref())
    .await;

    match result {
        Ok(_) => HttpResponse::Ok().json(serde_json::json!({"message": "Profile updated"})),
        Err(e) => {
            log::error!("Profile update error: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({"error": "Failed to update profile"}))
        }
    }
}

#[put("/api/profile/avatar")]
pub async fn upload_avatar(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
    config: web::Data<Config>,
    mut payload: Multipart,
) -> HttpResponse {
    let claims = match require_auth(&req) {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    while let Some(item) = payload.next().await {
        let mut field = match item {
            Ok(f) => f,
            Err(e) => return HttpResponse::BadRequest().json(serde_json::json!({"error": e.to_string()})),
        };

        let content_disposition = match field.content_disposition() {
            Some(cd) => cd.clone(),
            None => continue,
        };
        let field_name = content_disposition.get_name().unwrap_or("");
        if field_name != "avatar" {
            continue;
        }

        let filename = content_disposition
            .get_filename()
            .map(|f: &str| f.to_string())
            .unwrap_or_else(|| "avatar.png".to_string());

        let ext = filename.rsplit('.').next().unwrap_or("png");
        let save_name = format!("{}_{}.{}", claims.sub, uuid::Uuid::new_v4(), ext);
        let save_path = format!("{}/avatars/{}", config.upload_dir, save_name);

        let mut file = match std::fs::File::create(&save_path) {
            Ok(f) => f,
            Err(e) => {
                log::error!("File create error: {}", e);
                return HttpResponse::InternalServerError().json(serde_json::json!({"error": "Failed to save avatar"}));
            }
        };

        while let Some(chunk) = field.next().await {
            let bytes = match chunk {
                Ok(b) => b,
                Err(e) => return HttpResponse::BadRequest().json(serde_json::json!({"error": e.to_string()})),
            };
            if file.write_all(&bytes).is_err() {
                return HttpResponse::InternalServerError().json(serde_json::json!({"error": "Write error"}));
            }
        }

        let relative_path = format!("avatars/{}", save_name);
        let _ = sqlx::query("UPDATE users SET avatar_path = ?, updated_at = datetime('now') WHERE id = ?")
            .bind(&relative_path)
            .bind(&claims.sub)
            .execute(pool.get_ref())
            .await;

        return HttpResponse::Ok().json(serde_json::json!({
            "message": "Avatar uploaded",
            "path": relative_path,
        }));
    }

    HttpResponse::BadRequest().json(serde_json::json!({"error": "No avatar field found in upload"}))
}
