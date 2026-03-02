use actix_multipart::Multipart;
use actix_web::{HttpRequest, HttpResponse, delete, get, post, web};
use futures_util::StreamExt;
use sqlx::SqlitePool;
use std::io::Write;

use crate::config::Config;
use crate::middleware::auth::{extract_claims, require_auth};
use crate::models::{PaginatedResponse, Wallpaper, WallpaperListQuery, WallpaperWithLikes};

/// Public: list approved wallpapers with optional resolution filter and pagination.
#[get("/api/wallpapers")]
pub async fn list_wallpapers(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
    config: web::Data<Config>,
    query: web::Query<WallpaperListQuery>,
) -> HttpResponse {
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(20).min(100);
    let offset = (page - 1) * per_page;
    let min_w = query.min_width.unwrap_or(0);
    let min_h = query.min_height.unwrap_or(0);

    // Optionally get the requesting user's id for liked_by_me
    let viewer_id = extract_claims(&req, &config.jwt_secret).map(|c| c.sub);

    let total: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM wallpapers WHERE status = 'approved' AND width >= ? AND height >= ?"
    )
    .bind(min_w)
    .bind(min_h)
    .fetch_one(pool.get_ref())
    .await
    .unwrap_or((0,));

    let wallpapers = sqlx::query_as::<_, Wallpaper>(
        "SELECT * FROM wallpapers WHERE status = 'approved' AND width >= ? AND height >= ? ORDER BY created_at DESC LIMIT ? OFFSET ?"
    )
    .bind(min_w)
    .bind(min_h)
    .bind(per_page as i64)
    .bind(offset as i64)
    .fetch_all(pool.get_ref())
    .await
    .unwrap_or_default();

    let mut items = Vec::with_capacity(wallpapers.len());
    for wp in wallpapers {
        let (like_count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM likes WHERE wallpaper_id = ?"
        )
        .bind(&wp.id)
        .fetch_one(pool.get_ref())
        .await
        .unwrap_or((0,));

        let liked_by_me = if let Some(ref uid) = viewer_id {
            sqlx::query_as::<_, (i64,)>(
                "SELECT COUNT(*) FROM likes WHERE wallpaper_id = ? AND user_id = ?"
            )
            .bind(&wp.id)
            .bind(uid)
            .fetch_one(pool.get_ref())
            .await
            .map(|(c,)| c > 0)
            .unwrap_or(false)
        } else {
            false
        };

        items.push(WallpaperWithLikes {
            wallpaper: wp,
            like_count,
            liked_by_me,
        });
    }

    HttpResponse::Ok().json(PaginatedResponse {
        data: items,
        page,
        per_page,
        total: total.0,
    })
}

/// Private: submit a wallpaper for moderator review.
#[post("/api/wallpapers")]
pub async fn submit_wallpaper(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
    config: web::Data<Config>,
    mut payload: Multipart,
) -> HttpResponse {
    let claims = match require_auth(&req) {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    let mut title = String::new();
    let mut description: Option<String> = None;
    let mut saved_path: Option<String> = None;
    let mut width: i64 = 0;
    let mut height: i64 = 0;
    let mut file_size: i64 = 0;

    while let Some(item) = payload.next().await {
        let mut field = match item {
            Ok(f) => f,
            Err(e) => return HttpResponse::BadRequest().json(serde_json::json!({"error": e.to_string()})),
        };

        let content_disposition = match field.content_disposition() {
            Some(cd) => cd.clone(),
            None => {
                while field.next().await.is_some() {}
                continue;
            }
        };
        let field_name = content_disposition.get_name().unwrap_or("").to_string();

        match field_name.as_str() {
            "title" => {
                let mut buf = Vec::new();
                while let Some(chunk) = field.next().await {
                    if let Ok(bytes) = chunk {
                        buf.extend_from_slice(&bytes);
                    }
                }
                title = String::from_utf8_lossy(&buf).to_string();
            }
            "description" => {
                let mut buf = Vec::new();
                while let Some(chunk) = field.next().await {
                    if let Ok(bytes) = chunk {
                        buf.extend_from_slice(&bytes);
                    }
                }
                description = Some(String::from_utf8_lossy(&buf).to_string());
            }
            "width" => {
                let mut buf = Vec::new();
                while let Some(chunk) = field.next().await {
                    if let Ok(bytes) = chunk {
                        buf.extend_from_slice(&bytes);
                    }
                }
                width = String::from_utf8_lossy(&buf).parse().unwrap_or(0);
            }
            "height" => {
                let mut buf = Vec::new();
                while let Some(chunk) = field.next().await {
                    if let Ok(bytes) = chunk {
                        buf.extend_from_slice(&bytes);
                    }
                }
                height = String::from_utf8_lossy(&buf).parse().unwrap_or(0);
            }
            "image" => {
                let filename = content_disposition
                    .get_filename()
                    .map(|f: &str| f.to_string())
                    .unwrap_or_else(|| "wallpaper.png".to_string());

                let ext = filename.rsplit('.').next().unwrap_or("png");
                let save_name = format!("{}.{}", uuid::Uuid::new_v4(), ext);
                let save_full = format!("{}/wallpapers/{}", config.upload_dir, save_name);

                let mut file = match std::fs::File::create(&save_full) {
                    Ok(f) => f,
                    Err(e) => {
                        log::error!("File create error: {}", e);
                        return HttpResponse::InternalServerError().json(serde_json::json!({"error": "Failed to save image"}));
                    }
                };

                let mut size: i64 = 0;
                while let Some(chunk) = field.next().await {
                    let bytes = match chunk {
                        Ok(b) => b,
                        Err(e) => return HttpResponse::BadRequest().json(serde_json::json!({"error": e.to_string()})),
                    };
                    size += bytes.len() as i64;
                    if file.write_all(&bytes).is_err() {
                        return HttpResponse::InternalServerError().json(serde_json::json!({"error": "Write error"}));
                    }
                }
                file_size = size;
                saved_path = Some(format!("wallpapers/{}", save_name));
            }
            _ => {
                // skip unknown fields
                while field.next().await.is_some() {}
            }
        }
    }

    let file_path = match saved_path {
        Some(p) => p,
        None => return HttpResponse::BadRequest().json(serde_json::json!({"error": "No image file provided"})),
    };

    if title.is_empty() {
        return HttpResponse::BadRequest().json(serde_json::json!({"error": "Title is required"}));
    }

    let id = uuid::Uuid::new_v4().to_string();
    let result = sqlx::query(
        "INSERT INTO wallpapers (id, user_id, title, description, file_path, width, height, file_size) VALUES (?, ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(&claims.sub)
    .bind(&title)
    .bind(&description)
    .bind(&file_path)
    .bind(width)
    .bind(height)
    .bind(file_size)
    .execute(pool.get_ref())
    .await;

    match result {
        Ok(_) => HttpResponse::Created().json(serde_json::json!({
            "id": id,
            "message": "Wallpaper submitted for review",
            "status": "pending"
        })),
        Err(e) => {
            log::error!("Wallpaper insert error: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({"error": "Failed to submit wallpaper"}))
        }
    }
}

/// Private: like or unlike a wallpaper (toggle).
#[post("/api/wallpapers/{id}/like")]
pub async fn toggle_like(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
    path: web::Path<String>,
) -> HttpResponse {
    let claims = match require_auth(&req) {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    let wallpaper_id = path.into_inner();

    let existing = sqlx::query_as::<_, (i64,)>(
        "SELECT COUNT(*) FROM likes WHERE user_id = ? AND wallpaper_id = ?"
    )
    .bind(&claims.sub)
    .bind(&wallpaper_id)
    .fetch_one(pool.get_ref())
    .await
    .unwrap_or((0,));

    if existing.0 > 0 {
        let _ = sqlx::query("DELETE FROM likes WHERE user_id = ? AND wallpaper_id = ?")
            .bind(&claims.sub)
            .bind(&wallpaper_id)
            .execute(pool.get_ref())
            .await;
        HttpResponse::Ok().json(serde_json::json!({"liked": false}))
    } else {
        let result = sqlx::query("INSERT INTO likes (user_id, wallpaper_id) VALUES (?, ?)")
            .bind(&claims.sub)
            .bind(&wallpaper_id)
            .execute(pool.get_ref())
            .await;
        match result {
            Ok(_) => HttpResponse::Ok().json(serde_json::json!({"liked": true})),
            Err(e) => {
                log::error!("Like insert error: {}", e);
                HttpResponse::BadRequest().json(serde_json::json!({"error": "Failed to like wallpaper"}))
            }
        }
    }
}

/// Private: delete a wallpaper you own.
#[delete("/api/wallpapers/{id}")]
pub async fn delete_wallpaper(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
    config: web::Data<Config>,
    path: web::Path<String>,
) -> HttpResponse {
    let claims = match require_auth(&req) {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    let wallpaper_id = path.into_inner();

    let wallpaper = sqlx::query_as::<_, Wallpaper>("SELECT * FROM wallpapers WHERE id = ?")
        .bind(&wallpaper_id)
        .fetch_optional(pool.get_ref())
        .await;

    let wallpaper = match wallpaper {
        Ok(Some(w)) => w,
        Ok(None) => return HttpResponse::NotFound().json(serde_json::json!({"error": "Wallpaper not found"})),
        Err(e) => {
            log::error!("Wallpaper query error: {}", e);
            return HttpResponse::InternalServerError().json(serde_json::json!({"error": "Query failed"}));
        }
    };

    // Only the owner or an admin can delete
    if wallpaper.user_id != claims.sub && claims.role != "admin" {
        return HttpResponse::Forbidden().json(serde_json::json!({"error": "You can only delete your own wallpapers"}));
    }

    // Delete the file from disk
    let full_path = format!("{}/{}", config.upload_dir, wallpaper.file_path);
    let _ = std::fs::remove_file(&full_path);

    let _ = sqlx::query("DELETE FROM wallpapers WHERE id = ?")
        .bind(&wallpaper_id)
        .execute(pool.get_ref())
        .await;

    HttpResponse::Ok().json(serde_json::json!({"message": "Wallpaper deleted"}))
}

/// Private: list the current user's own wallpapers (all statuses).
#[get("/api/wallpapers/mine")]
pub async fn my_wallpapers(
    req: HttpRequest,
    pool: web::Data<SqlitePool>,
) -> HttpResponse {
    let claims = match require_auth(&req) {
        Ok(c) => c,
        Err(e) => return e.error_response(),
    };

    let wallpapers = sqlx::query_as::<_, Wallpaper>(
        "SELECT * FROM wallpapers WHERE user_id = ? ORDER BY created_at DESC"
    )
    .bind(&claims.sub)
    .fetch_all(pool.get_ref())
    .await
    .unwrap_or_default();

    HttpResponse::Ok().json(wallpapers)
}
