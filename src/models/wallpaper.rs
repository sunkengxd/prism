use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Wallpaper {
    pub id: String,
    pub user_id: String,
    pub title: String,
    pub description: Option<String>,
    pub file_path: String,
    pub width: i64,
    pub height: i64,
    pub file_size: i64,
    pub status: String,
    pub review_note: Option<String>,
    pub reviewed_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
pub struct WallpaperWithLikes {
    #[serde(flatten)]
    pub wallpaper: Wallpaper,
    pub like_count: i64,
    pub liked_by_me: bool,
}

#[derive(Debug, Deserialize)]
pub struct WallpaperListQuery {
    pub page: Option<u32>,
    pub per_page: Option<u32>,
    pub min_width: Option<i64>,
    pub min_height: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct PaginatedResponse<T: Serialize> {
    pub data: Vec<T>,
    pub page: u32,
    pub per_page: u32,
    pub total: i64,
}

#[derive(Debug, Deserialize)]
pub struct ReviewRequest {
    pub status: String,
    pub review_note: Option<String>,
}
