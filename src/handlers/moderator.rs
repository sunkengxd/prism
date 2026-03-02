use actix_web::{HttpRequest, HttpResponse, get, put, web};
use sqlx::SqlitePool;

use crate::middleware::auth::require_role;
use crate::models::{ReviewRequest, Wallpaper};

/// Moderator: list all pending wallpaper submissions.
#[get("/api/mod/pending")]
pub async fn list_pending(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
) -> HttpResponse {
    let _claims = match require_role(&req, "moderator") {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    let wallpapers = sqlx::query_as::<_, Wallpaper>(
        "SELECT * FROM wallpapers WHERE status = 'pending' ORDER BY created_at ASC"
    )
    .fetch_all(pool.get_ref())
    .await
    .unwrap_or_default();

    HttpResponse::Ok().json(wallpapers)
}

/// Moderator: approve or reject a wallpaper submission.
#[put("/api/mod/review/{id}")]
pub async fn review_wallpaper(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
    path: web::Path<String>,
    body: web::Json<ReviewRequest>,
) -> HttpResponse {
    let claims = match require_role(&req, "moderator") {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    let wallpaper_id = path.into_inner();

    if body.status != "approved" && body.status != "rejected" {
        return HttpResponse::BadRequest().json(serde_json::json!({
            "error": "Status must be 'approved' or 'rejected'"
        }));
    }

    let exists = sqlx::query_as::<_, (i64,)>(
        "SELECT COUNT(*) FROM wallpapers WHERE id = ? AND status = 'pending'"
    )
    .bind(&wallpaper_id)
    .fetch_one(pool.get_ref())
    .await
    .unwrap_or((0,));

    if exists.0 == 0 {
        return HttpResponse::NotFound().json(serde_json::json!({
            "error": "Pending wallpaper not found"
        }));
    }

    let result = sqlx::query(
        "UPDATE wallpapers SET status = ?, review_note = ?, reviewed_by = ?, updated_at = datetime('now') WHERE id = ?"
    )
    .bind(&body.status)
    .bind(&body.review_note)
    .bind(&claims.sub)
    .bind(&wallpaper_id)
    .execute(pool.get_ref())
    .await;

    match result {
        Ok(_) => HttpResponse::Ok().json(serde_json::json!({
            "message": format!("Wallpaper {}", body.status),
            "wallpaper_id": wallpaper_id,
        })),
        Err(e) => {
            log::error!("Review update error: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({"error": "Review failed"}))
        }
    }
}

/// Moderator: view review history (all non-pending wallpapers reviewed).
#[get("/api/mod/history")]
pub async fn review_history(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
) -> HttpResponse {
    let _claims = match require_role(&req, "moderator") {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    let wallpapers = sqlx::query_as::<_, Wallpaper>(
        "SELECT * FROM wallpapers WHERE status != 'pending' AND reviewed_by IS NOT NULL ORDER BY updated_at DESC"
    )
    .fetch_all(pool.get_ref())
    .await
    .unwrap_or_default();

    HttpResponse::Ok().json(wallpapers)
}
