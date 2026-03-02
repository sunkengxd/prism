use actix_web::{HttpRequest, HttpResponse, delete, get, put, web};
use serde::Deserialize;
use sqlx::SqlitePool;

use crate::middleware::auth::require_role;
use crate::models::UserPublic;

#[derive(Deserialize)]
pub struct SetRoleRequest {
    pub role: String,
}

/// Admin: list all users.
#[get("/api/admin/users")]
pub async fn list_users(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
) -> HttpResponse {
    let _claims = match require_role(&req, "admin") {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    let users = sqlx::query_as::<_, crate::models::User>(
        "SELECT * FROM users ORDER BY created_at DESC"
    )
    .fetch_all(pool.get_ref())
    .await
    .unwrap_or_default();

    let public_users: Vec<UserPublic> = users.into_iter().map(UserPublic::from).collect();
    HttpResponse::Ok().json(public_users)
}

/// Admin: set a user's role (user / moderator / admin).
#[put("/api/admin/users/{id}/role")]
pub async fn set_user_role(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
    path: web::Path<String>,
    body: web::Json<SetRoleRequest>,
) -> HttpResponse {
    let _claims = match require_role(&req, "admin") {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    let user_id = path.into_inner();

    if !["user", "moderator", "admin"].contains(&body.role.as_str()) {
        return HttpResponse::BadRequest().json(serde_json::json!({
            "error": "Role must be 'user', 'moderator', or 'admin'"
        }));
    }

    let result = sqlx::query(
        "UPDATE users SET role = ?, updated_at = datetime('now') WHERE id = ?"
    )
    .bind(&body.role)
    .bind(&user_id)
    .execute(pool.get_ref())
    .await;

    match result {
        Ok(r) if r.rows_affected() > 0 => {
            HttpResponse::Ok().json(serde_json::json!({
                "message": format!("User role updated to {}", body.role),
                "user_id": user_id,
            }))
        }
        Ok(_) => HttpResponse::NotFound().json(serde_json::json!({"error": "User not found"})),
        Err(e) => {
            log::error!("Role update error: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({"error": "Failed to update role"}))
        }
    }
}

/// Admin: delete any user account.
#[delete("/api/admin/users/{id}")]
pub async fn delete_user(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
    path: web::Path<String>,
) -> HttpResponse {
    let claims = match require_role(&req, "admin") {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    let user_id = path.into_inner();

    if user_id == claims.sub {
        return HttpResponse::BadRequest().json(serde_json::json!({"error": "Cannot delete your own account"}));
    }

    let result = sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(&user_id)
        .execute(pool.get_ref())
        .await;

    match result {
        Ok(r) if r.rows_affected() > 0 => {
            HttpResponse::Ok().json(serde_json::json!({"message": "User deleted", "user_id": user_id}))
        }
        Ok(_) => HttpResponse::NotFound().json(serde_json::json!({"error": "User not found"})),
        Err(e) => {
            log::error!("User delete error: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({"error": "Failed to delete user"}))
        }
    }
}

/// Admin: system statistics.
#[get("/api/admin/stats")]
pub async fn system_stats(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
) -> HttpResponse {
    let _claims = match require_role(&req, "admin") {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    let (total_users,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(pool.get_ref()).await.unwrap_or((0,));
    let (total_wallpapers,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM wallpapers")
        .fetch_one(pool.get_ref()).await.unwrap_or((0,));
    let (pending,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM wallpapers WHERE status = 'pending'")
        .fetch_one(pool.get_ref()).await.unwrap_or((0,));
    let (approved,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM wallpapers WHERE status = 'approved'")
        .fetch_one(pool.get_ref()).await.unwrap_or((0,));
    let (rejected,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM wallpapers WHERE status = 'rejected'")
        .fetch_one(pool.get_ref()).await.unwrap_or((0,));
    let (total_likes,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM likes")
        .fetch_one(pool.get_ref()).await.unwrap_or((0,));

    HttpResponse::Ok().json(serde_json::json!({
        "total_users": total_users,
        "total_wallpapers": total_wallpapers,
        "pending_submissions": pending,
        "approved_wallpapers": approved,
        "rejected_wallpapers": rejected,
        "total_likes": total_likes,
    }))
}
